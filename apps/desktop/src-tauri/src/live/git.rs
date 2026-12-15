use super::{files::SavedFile, id, now};
use ogk_core::preview::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub remote: String,
    pub branch: String,
    pub author_name: String,
    pub author_email: String,
    pub auth: String,
    #[serde(default)]
    pub allow_empty: bool,
}
#[derive(Clone, Deserialize, Serialize)]
pub struct Config {
    pub settings: Settings,
    pub instance: String,
    pub checked_at: String,
}

#[derive(Clone)]
pub struct Check {
    pub settings: Settings,
    pub info: Value,
    pub empty: bool,
}

#[derive(Clone)]
pub struct Change {
    pub path: String,
    pub file: SavedFile,
    pub state: &'static str,
    pub blob: String,
}

#[derive(Clone)]
pub struct Workspace {
    bin: PathBuf,
    root: PathBuf,
    settings: Settings,
    #[cfg(test)]
    local_remote: bool,
}

const SSH: &str = "ssh -F none -oBatchMode=yes -oIdentityFile=none -oStrictHostKeyChecking=yes -oPreferredAuthentications=publickey -oPasswordAuthentication=no -oKbdInteractiveAuthentication=no";
const HOOK: &str = r#"#!/bin/sh
IFS=' ' read -r local_ref local_oid remote_ref remote_oid || exit 1
[ "$remote_ref" = "$OGK_EXPECT_REF" ] || exit 1
[ "$local_oid" = "$OGK_EXPECT_COMMIT" ] || exit 1
[ "$remote_oid" = "$OGK_EXPECT_BASE" ] || exit 1
if IFS= read -r unexpected; then exit 1; fi
"#;

impl Settings {
    pub fn validate(mut self) -> Result<Self> {
        let input = self.remote.trim();
        let path = match self.auth.as_str() {
            "https" => input.strip_prefix("https://github.com/"),
            "ssh" => input
                .strip_prefix("git@github.com:")
                .or_else(|| input.strip_prefix("ssh://git@github.com/")),
            _ => None,
        }
        .ok_or_else(|| Error::new("GIT_REMOTE_INVALID"))?;
        let (owner, repo) = path
            .split_once('/')
            .ok_or_else(|| Error::new("GIT_REMOTE_INVALID"))?;
        let repo = repo.strip_suffix(".git").unwrap_or(repo);
        if owner.is_empty()
            || owner.len() > 39
            || !owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || owner.starts_with('-')
            || owner.ends_with('-')
            || repo.is_empty()
            || repo.len() > 100
            || repo.starts_with('.')
            || repo.ends_with('.')
            || !repo
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        {
            return Err(Error::new("GIT_REMOTE_INVALID"));
        }
        self.remote = if self.auth == "https" {
            format!("https://github.com/{owner}/{repo}.git")
        } else {
            format!("git@github.com:{owner}/{repo}.git")
        };
        if self.branch.is_empty()
            || self.branch.len() > 200
            || self.branch.starts_with(['-', '/'])
            || self.branch.starts_with("refs/")
            || matches!(self.branch.as_str(), "HEAD" | "@")
            || self.branch.contains("..")
            || self.branch.contains("@{")
            || self.branch.ends_with('.')
            || self.branch.chars().any(|c| {
                c.is_whitespace()
                    || c.is_control()
                    || matches!(c, ':' | '^' | '~' | '?' | '*' | '[' | '\\')
            })
            || self
                .branch
                .split('/')
                .any(|part| part.is_empty() || part.starts_with('.') || part.ends_with(".lock"))
        {
            return Err(Error::new("GIT_BRANCH_INVALID"));
        }
        self.author_name = self.author_name.trim().into();
        self.author_email = self.author_email.trim().into();
        if self.author_name.is_empty()
            || self.author_name.len() > 180
            || self
                .author_name
                .chars()
                .any(|c| c.is_control() || matches!(c, '<' | '>'))
            || self.author_email.len() > 254
            || self
                .author_email
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '/'))
            || !self
                .author_email
                .split_once('@')
                .is_some_and(|(name, host)| {
                    !name.is_empty()
                        && !host.contains('@')
                        && host.split('.').count() >= 2
                        && host.split('.').all(|part| {
                            !part.is_empty()
                                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                        })
                })
        {
            return Err(Error::new("GIT_AUTHOR_INVALID"));
        }
        Ok(self)
    }
    fn branch_ref(&self) -> String {
        format!("refs/heads/{}", self.branch)
    }
}

impl Config {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            instance: id(),
            checked_at: now(),
        }
    }
    pub fn public(&self) -> Value {
        let mut view = serde_json::to_value(&self.settings).unwrap_or(Value::Null);
        view["checkedAt"] = json!(self.checked_at);
        view["state"] = json!("checked");
        view
    }
}

pub async fn installed(root: &Path) -> Result<Value> {
    let bin = git_binary()?;
    let command = command(&bin, root, None);
    let version = text(run(command, &["--version"], None, true, "GIT_NOT_FOUND").await?)?;
    let version = version
        .strip_prefix("git version ")
        .and_then(|s| s.split_whitespace().next())
        .filter(|s| {
            s.len() < 50
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        })
        .ok_or_else(|| Error::new("GIT_NOT_FOUND"))?;
    let gcm = gcm_binary().is_some();
    let ssh = ssh_tool("ssh").is_some();
    Ok(json!({"version":version,"https":gcm,"ssh":ssh}))
}

pub async fn check(root: &Path, settings: Settings, interactive: bool) -> Result<Check> {
    let info = installed(root).await?;
    let bin = git_binary()?;
    let settings = settings.validate()?;
    let reference = settings.branch_ref();
    let cmd = command(&bin, root, None);
    run(
        cmd,
        &["check-ref-format", &reference],
        None,
        false,
        "GIT_BRANCH_INVALID",
    )
    .await?;
    if settings.auth == "https" {
        let program = gcm_binary().ok_or_else(|| Error::new("GIT_GCM_MISSING"))?;
        if interactive {
            run(
                command(&program, root, Some("gcm")),
                &["github", "login", "--help"],
                None,
                false,
                "GIT_GCM_UNSUPPORTED",
            )
            .await?;
            run(
                command(&program, root, Some("gcm")),
                &["github", "login"],
                None,
                false,
                "GIT_LOGIN_CANCELLED",
            )
            .await?;
        }
    } else {
        check_ssh(root).await?;
    }
    let workspace = Workspace {
        bin,
        root: root.into(),
        settings: settings.clone(),
        #[cfg(test)]
        local_remote: false,
    };
    let (base, empty) = workspace.remote_state().await?;
    if base.is_none() && !empty {
        return Err(Error::new("GIT_BRANCH_MISSING"));
    }
    Ok(Check {
        settings,
        info: json!({"git":info,"baseOid":base,"empty":empty,"remoteRead":true,
        "authToolReady":true,"publishPermission":"unknown","checkedAt":now()}),
        empty,
    })
}

async fn check_ssh(root: &Path) -> Result<()> {
    ssh_tool("ssh").ok_or_else(|| Error::new("SSH_NOT_FOUND"))?;
    let keygen = ssh_tool("ssh-keygen").ok_or_else(|| Error::new("SSH_NOT_FOUND"))?;
    let key = user_profile()
        .ok_or_else(|| Error::new("SSH_HOST_UNVERIFIED"))?
        .join(".ssh")
        .join("known_hosts");
    let key = key
        .to_str()
        .ok_or_else(|| Error::new("SSH_HOST_UNVERIFIED"))?;
    run(
        command(&keygen, root, Some("ssh")),
        &["-F", "github.com", "-f", key],
        None,
        false,
        "SSH_HOST_UNVERIFIED",
    )
    .await?;
    let agent = ssh_tool("ssh-add").ok_or_else(|| Error::new("SSH_NOT_FOUND"))?;
    run(
        command(&agent, root, Some("ssh")),
        &["-l"],
        None,
        false,
        "SSH_AUTH_FAILED",
    )
    .await?;
    Ok(())
}

impl Workspace {
    pub async fn open(app: &Path, account: &str, config: &Config) -> Result<Self> {
        if !super::valid_id(account) || !super::valid_id(&config.instance) {
            return Err(workspace_error());
        }
        let root = create_dir_chain(app, &["git", account, &config.instance])?;
        let bin = git_binary()?;
        let settings = config.settings.clone().validate()?;
        let workspace = Self {
            bin,
            root,
            settings,
            #[cfg(test)]
            local_remote: false,
        };
        workspace.initialize().await?;
        Ok(workspace)
    }

    async fn initialize(&self) -> Result<()> {
        let root = &self.root;
        let config = root.join("config");
        if !config.exists() {
            if fs::read_dir(root)
                .map_err(|_| workspace_error())?
                .next()
                .is_some()
            {
                return Err(workspace_error());
            }
            run(
                command(&self.bin, root, None),
                &[
                    "init",
                    "--bare",
                    "--template=",
                    "--object-format=sha1",
                    "--initial-branch=ogk",
                ],
                None,
                false,
                "GIT_WORKSPACE_INVALID",
            )
            .await?;
            fs::write(&config, config_contents()).map_err(|_| workspace_error())?;
        }
        self.verify()
    }

    fn verify(&self) -> Result<()> {
        if fs::canonicalize(&self.root).map_err(|_| workspace_error())? != self.root
            || !regular(&self.root.join("config"))
            || !regular(&self.root.join("HEAD"))
            || fs::read(self.root.join("config")).map_err(|_| workspace_error())?
                != config_contents().as_bytes()
            || fs::symlink_metadata(self.root.join("config.worktree")).is_ok()
            || fs::symlink_metadata(self.root.join("objects/info/alternates")).is_ok()
            || fs::symlink_metadata(self.root.join("objects/info/http-alternates")).is_ok()
        {
            return Err(workspace_error());
        }
        ensure_plain_tree(&self.root.join("objects"))?;
        ensure_plain_tree(&self.root.join("refs"))?;
        Ok(())
    }

    pub async fn remote_state(&self) -> Result<(Option<String>, bool)> {
        let mut cmd = self.remote_command(false)?;
        cmd.arg("-c").arg("http.followRedirects=false");
        let remote = &self.settings.remote;
        let failure = if self.settings.auth == "https" {
            "GIT_REMOTE_READ_FAILED"
        } else {
            "SSH_AUTH_FAILED"
        };
        let out = text(run(cmd, &["ls-remote", "--refs", remote], None, true, failure).await?)?;
        let reference = self.settings.branch_ref();
        let mut found = None;
        for line in out.lines() {
            let (oid, name) = line
                .split_once('\t')
                .ok_or_else(|| Error::new("GIT_REMOTE_READ_FAILED"))?;
            if !valid_oid(oid) {
                return Err(Error::new("GIT_REMOTE_READ_FAILED"));
            }
            if name == reference {
                if found.replace(oid.to_owned()).is_some() {
                    return Err(Error::new("GIT_REMOTE_READ_FAILED"));
                }
            }
        }
        let empty = out.is_empty();
        Ok((found, empty))
    }

    pub async fn base(&self) -> Result<Option<String>> {
        let (base, empty) = self.remote_state().await?;
        match base {
            Some(base) => Ok(Some(base)),
            None if empty && self.settings.allow_empty => Ok(None),
            _ => Err(Error::new("GIT_BRANCH_MISSING")),
        }
    }

    pub async fn fetch(&self) -> Result<Option<String>> {
        let base = self.base().await?;
        if let Some(oid) = &base {
            let cmd = self.remote_command(true)?;
            run(
                cmd,
                &[
                    "fetch",
                    "--no-tags",
                    "--no-write-fetch-head",
                    "--no-auto-maintenance",
                    &self.settings.remote,
                    &self.settings.branch_ref(),
                ],
                None,
                false,
                "GIT_REMOTE_READ_FAILED",
            )
            .await?;
            let type_ = text(
                run(
                    self.local_command()?,
                    &["cat-file", "-t", oid],
                    None,
                    true,
                    "GIT_DIVERGED",
                )
                .await?,
            )?;
            if type_ != "commit" || self.base().await? != base {
                return Err(Error::new("GIT_DIVERGED"));
            }
        }
        Ok(base)
    }

    fn remote_command(&self, workspace: bool) -> Result<Command> {
        let auth = self.settings.auth.as_str();
        let mut cmd = if workspace {
            self.verify()?;
            command(&self.bin, &self.root, Some(auth))
        } else {
            command(&self.bin, &self.root, Some(auth))
        };
        if workspace {
            cmd.env("GIT_DIR", &self.root);
        }
        #[cfg(test)]
        if self.local_remote {
            cmd.env("GIT_ALLOW_PROTOCOL", "file");
            return Ok(cmd);
        }
        if auth == "https" {
            gcm_binary().ok_or_else(|| Error::new("GIT_GCM_MISSING"))?;
            cmd.env("GIT_ALLOW_PROTOCOL", "https").args([
                "-c",
                "credential.helper=",
                "-c",
                "credential.helper=manager",
                "-c",
                "credential.interactive=false",
                "-c",
                "http.followRedirects=false",
                "-c",
                "http.sslVerify=true",
            ]);
        } else {
            let ssh = ssh_tool("ssh").ok_or_else(|| Error::new("SSH_NOT_FOUND"))?;
            let tool_dir = ssh.parent().ok_or_else(workspace_error)?;
            let paths =
                env::join_paths(std::iter::once(tool_dir.to_path_buf()).chain(trusted_path()))
                    .map_err(|_| workspace_error())?;
            cmd.env("PATH", paths)
                .env("GIT_ALLOW_PROTOCOL", "ssh")
                .env("GIT_SSH_COMMAND", SSH)
                .env("GIT_SSH_VARIANT", "ssh");
        }
        Ok(cmd)
    }

    fn local_command(&self) -> Result<Command> {
        self.verify()?;
        let mut cmd = command(&self.bin, &self.root, None);
        cmd.env("GIT_DIR", &self.root);
        Ok(cmd)
    }

    pub async fn changes(&self, base: Option<&str>, source: Vec<SavedFile>) -> Result<Vec<Change>> {
        let mut tree = BTreeMap::new();
        if let Some(oid) = base {
            let bytes = run(
                self.local_command()?,
                &["ls-tree", "-r", "-t", "-z", "--full-tree", oid],
                None,
                true,
                "GIT_WORKSPACE_INVALID",
            )
            .await?;
            for record in bytes.split(|b| *b == 0).filter(|record| !record.is_empty()) {
                let record =
                    std::str::from_utf8(record).map_err(|_| Error::new("GIT_PATH_CONFLICT"))?;
                let (meta, path) = record.split_once('\t').ok_or_else(workspace_error)?;
                let (mode, rest) = meta.split_once(' ').ok_or_else(workspace_error)?;
                let (_, oid) = rest.split_once(' ').ok_or_else(workspace_error)?;
                if !valid_oid(oid) {
                    return Err(workspace_error());
                }
                tree.entry(fold(path)).or_insert_with(Vec::new).push((
                    path.to_owned(),
                    mode.to_owned(),
                    oid.to_owned(),
                ));
            }
        }
        let mut seen = BTreeSet::new();
        let mut changes = Vec::new();
        for file in source {
            if file.fingerprint.len() != 64
                || !file
                    .fingerprint
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err(workspace_error());
            }
            let path = format!("ogk/{}/{}", file.fingerprint, file.filename);
            let blob = self.hash_file(&file, false).await?;
            let parents = ["ogk".to_owned(), format!("ogk/{}", file.fingerprint)];
            let parent_conflict = parents.iter().any(|parent| {
                tree.get(&fold(parent)).is_some_and(|entries| {
                    entries.len() != 1 || entries[0].0 != *parent || entries[0].1 != "040000"
                })
            });
            let folded = fold(&path);
            let state = if !seen.insert(folded.clone()) || parent_conflict {
                "conflict"
            } else {
                match tree.get(&folded).map(Vec::as_slice) {
                    None => "add",
                    Some([(existing, mode, oid)])
                        if existing == &path && mode == "100644" && oid == &blob =>
                    {
                        "same"
                    }
                    _ => "conflict",
                }
            };
            changes.push(Change {
                path,
                file,
                state,
                blob,
            });
        }
        Ok(changes)
    }

    async fn hash_file(&self, file: &SavedFile, write: bool) -> Result<String> {
        let file = file.clone();
        let data = tokio::task::spawn_blocking(move || file.verified(true))
            .await
            .map_err(|_| workspace_error())??
            .ok_or_else(workspace_error)?;
        let mut args = vec!["hash-object", "--no-filters", "--stdin"];
        if write {
            args.push("-w");
        }
        oid(run(
            self.local_command()?,
            &args,
            Some(data),
            true,
            "GIT_WORKSPACE_INVALID",
        )
        .await?)
    }

    pub async fn commit(
        &self,
        base: Option<&str>,
        changes: &[Change],
        job: &str,
    ) -> Result<String> {
        let temp = tempfile::Builder::new()
            .prefix("index-")
            .tempdir_in(&self.root)
            .map_err(|_| workspace_error())?;
        let index = temp.path().join("index");
        let indexed = || -> Result<Command> {
            let mut cmd = self.local_command()?;
            cmd.env("GIT_INDEX_FILE", &index);
            Ok(cmd)
        };
        let args = if let Some(base) = base {
            vec!["read-tree", base]
        } else {
            vec!["read-tree", "--empty"]
        };
        run(indexed()?, &args, None, false, "GIT_WORKSPACE_INVALID").await?;
        let mut approved = BTreeSet::new();
        for change in changes.iter().filter(|change| change.state == "add") {
            let blob = self.hash_file(&change.file, true).await?;
            if blob != change.blob {
                return Err(Error::new("FILE_CHANGED"));
            }
            let entry = format!("100644,{blob},{}", change.path);
            run(
                indexed()?,
                &["update-index", "--add", "--cacheinfo", &entry],
                None,
                false,
                "GIT_WORKSPACE_INVALID",
            )
            .await?;
            approved.insert(change.path.as_bytes());
        }
        let tree = oid(run(
            indexed()?,
            &["write-tree"],
            None,
            true,
            "GIT_WORKSPACE_INVALID",
        )
        .await?)?;
        let base_tree = match base {
            Some(base) => oid(run(
                self.local_command()?,
                &["rev-parse", &format!("{base}^{{tree}}")],
                None,
                true,
                "GIT_WORKSPACE_INVALID",
            )
            .await?)?,
            None => oid(run(
                self.local_command()?,
                &["mktree"],
                None,
                true,
                "GIT_WORKSPACE_INVALID",
            )
            .await?)?,
        };
        let diff = run(
            self.local_command()?,
            &[
                "diff-tree",
                "-r",
                "--no-renames",
                "--name-status",
                "-z",
                &base_tree,
                &tree,
            ],
            None,
            true,
            "GIT_WORKSPACE_INVALID",
        )
        .await?;
        let records = diff
            .split(|b| *b == 0)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();
        if records.len() != approved.len() * 2
            || records
                .chunks_exact(2)
                .any(|pair| pair[0] != b"A" || !approved.remove(pair[1]))
        {
            return Err(workspace_error());
        }
        let mut cmd = self.local_command()?;
        cmd.env("GIT_AUTHOR_NAME", &self.settings.author_name)
            .env("GIT_AUTHOR_EMAIL", &self.settings.author_email)
            .env("GIT_COMMITTER_NAME", &self.settings.author_name)
            .env("GIT_COMMITTER_EMAIL", &self.settings.author_email);
        let mut args = vec!["commit-tree", &tree, "-m", "Save OGK attachments"];
        if let Some(base) = base {
            args.extend(["-p", base]);
        }
        let commit = oid(run(cmd, &args, None, true, "GIT_WORKSPACE_INVALID").await?)?;
        if !super::valid_id(job) {
            return Err(workspace_error());
        }
        run(
            self.local_command()?,
            &["update-ref", &format!("refs/ogk/jobs/{job}"), &commit],
            None,
            false,
            "GIT_WORKSPACE_INVALID",
        )
        .await?;
        Ok(commit)
    }

    pub async fn verify_commit(&self, job: &str, commit: &str) -> Result<()> {
        if !super::valid_id(job) || !valid_oid(commit) {
            return Err(workspace_error());
        }
        let reference = format!("refs/ogk/jobs/{job}");
        let stored = oid(run(
            self.local_command()?,
            &["rev-parse", "--verify", &reference],
            None,
            true,
            "GIT_WORKSPACE_INVALID",
        )
        .await?)?;
        if stored != commit {
            return Err(workspace_error());
        }
        Ok(())
    }

    pub async fn push(&self, commit: &str, base: Option<&str>) -> Result<()> {
        if !valid_oid(commit) || base.is_some_and(|oid| !valid_oid(oid)) {
            return Err(workspace_error());
        }
        let refname = self.settings.branch_ref();
        let hooks = tempfile::Builder::new()
            .prefix("push-")
            .tempdir_in(&self.root)
            .map_err(|_| workspace_error())?;
        let file = hooks.path().join("pre-push");
        fs::write(&file, HOOK).map_err(|_| workspace_error())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o700))
                .map_err(|_| workspace_error())?;
        }
        let mut cmd = self.remote_command(true)?;
        let mut hooks_config = std::ffi::OsString::from("core.hooksPath=");
        hooks_config.push(hooks.path());
        cmd.arg("-c")
            .arg(hooks_config)
            .env("OGK_EXPECT_REF", &refname)
            .env("OGK_EXPECT_COMMIT", commit)
            .env(
                "OGK_EXPECT_BASE",
                base.unwrap_or("0000000000000000000000000000000000000000"),
            );
        let refspec = format!("{commit}:{refname}");
        run(
            cmd,
            &["push", "--no-follow-tags", &self.settings.remote, &refspec],
            None,
            false,
            "GIT_PUSH_FAILED",
        )
        .await?;
        Ok(())
    }
}

fn trusted_path() -> Vec<PathBuf> {
    if cfg!(windows) {
        vec![
            PathBuf::from(r"C:\Program Files\Git\mingw64\bin"),
            PathBuf::from(r"C:\Program Files\Git\cmd"),
            PathBuf::from(r"C:\Program Files\Git\usr\bin"),
            PathBuf::from(r"C:\Windows\System32\OpenSSH"),
            PathBuf::from(r"C:\Windows\System32"),
        ]
    } else {
        [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/usr/local/share/gcm-core",
            "/usr/bin",
            "/bin",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect()
    }
}
fn find(program: &str) -> Option<PathBuf> {
    trusted_path()
        .into_iter()
        .map(|dir| {
            dir.join(if cfg!(windows) {
                format!("{program}.exe")
            } else {
                program.into()
            })
        })
        .find(|file| file.is_absolute() && file.is_file())
}
fn git_binary() -> Result<PathBuf> {
    find("git").ok_or_else(|| Error::new("GIT_NOT_FOUND"))
}
fn gcm_binary() -> Option<PathBuf> {
    find("git-credential-manager").or_else(|| {
        #[cfg(windows)]
        {
            let installed = PathBuf::from(
                r"C:\Program Files\Git\mingw64\libexec\git-core\git-credential-manager.exe",
            );
            installed.is_file().then_some(installed)
        }
        #[cfg(not(windows))]
        {
            None
        }
    })
}
fn ssh_tool(program: &str) -> Option<PathBuf> {
    find(program)
}
fn user_profile() -> Option<PathBuf> {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}
fn config_contents() -> &'static str {
    "[core]\n\trepositoryformatversion = 0\n\tbare = true\n\tfilemode = true\n[gc]\n\tauto = 0\n[maintenance]\n\tauto = false\n"
}
fn command(program: &Path, directory: &Path, auth: Option<&str>) -> Command {
    let mut cmd = Command::new(program);
    cmd.current_dir(directory).env_clear().kill_on_drop(true);
    if let Ok(paths) = env::join_paths(trusted_path()) {
        cmd.env("PATH", paths);
    }
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_SYSTEM", null)
        .env("GIT_CONFIG_GLOBAL", null)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PROTOCOL_FROM_USER", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("LC_ALL", "C")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GCM_INTERACTIVE", "Never");
    if matches!(auth, Some("https" | "gcm" | "ssh")) {
        for key in [
            "HOME",
            "USERPROFILE",
            "LOGNAME",
            "USER",
            "APPDATA",
            "LOCALAPPDATA",
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
            "SSH_AUTH_SOCK",
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "TMPDIR",
        ] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
    }
    if cfg!(windows) {
        for key in ["SystemRoot", "WINDIR", "COMSPEC", "TEMP", "TMP"] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
    }
    if auth == Some("gcm") {
        cmd.env_remove("GCM_INTERACTIVE");
    }
    if program.file_stem() == Some(OsStr::new("git")) {
        if let Some(parent) = directory.parent() {
            cmd.env("GIT_CEILING_DIRECTORIES", parent);
        }
        cmd.arg("-c").arg(format!("core.hooksPath={null}"));
        cmd.args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "protocol.ext.allow=never",
            "-c",
            "protocol.version=2",
        ]);
    }
    cmd
}

#[cfg(unix)]
struct ProcessGroup(Option<i32>);

#[cfg(unix)]
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        if let Some(id) = self.0 {
            // Each command has a new process group, so cancelling Git also stops its transport helpers.
            unsafe { libc::kill(-id, libc::SIGKILL) };
        }
    }
}

async fn run(
    mut cmd: Command,
    args: &[&str],
    input: Option<fs::File>,
    output: bool,
    code: &'static str,
) -> Result<Vec<u8>> {
    cmd.args(args)
        .stdin(input.map_or_else(Stdio::null, Stdio::from))
        .stderr(Stdio::null())
        .stdout(if output {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd.spawn().map_err(|_| Error::new(code))?;
    #[cfg(unix)]
    let mut group = ProcessGroup(child.id().and_then(|id| i32::try_from(id).ok()));
    let task = async {
        let mut bytes = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            stdout
                .take(32 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes)
                .await
                .map_err(|_| Error::new(code))?;
            if bytes.len() > 32 * 1024 * 1024 {
                return Err(Error::new(code));
            }
        }
        let status = child.wait().await.map_err(|_| Error::new(code))?;
        #[cfg(unix)]
        {
            group.0 = None;
        }
        if !status.success() {
            return Err(Error::new(code));
        }
        Ok(bytes)
    };
    timeout(
        Duration::from_secs(if args == ["github", "login"] { 180 } else { 45 }),
        task,
    )
    .await
    .map_err(|_| Error::new("GIT_TIMEOUT"))?
}

fn create_dir_chain(root: &Path, parts: &[&str]) -> Result<PathBuf> {
    let mut path = fs::canonicalize(root).map_err(|_| workspace_error())?;
    for part in parts {
        path.push(part);
        match fs::create_dir(&path) {
            Ok(()) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
                        .map_err(|_| workspace_error())?;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(workspace_error()),
        }
        let metadata = fs::symlink_metadata(&path).map_err(|_| workspace_error())?;
        if !metadata.is_dir()
            || reparse(&metadata)
            || fs::canonicalize(&path).map_err(|_| workspace_error())? != path
        {
            return Err(workspace_error());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if metadata.mode() & 0o022 != 0 || metadata.uid() != unsafe { libc::geteuid() } {
                return Err(workspace_error());
            }
        }
    }
    Ok(path)
}
fn reparse(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}
fn regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && !reparse(&meta))
}
fn ensure_plain_tree(path: &Path) -> Result<()> {
    // Git objects and refs must stay within the private bare workspace.
    let mut directories = vec![path.to_owned()];
    while let Some(dir) = directories.pop() {
        let meta = fs::symlink_metadata(&dir).map_err(|_| workspace_error())?;
        if !meta.is_dir() || reparse(&meta) {
            return Err(workspace_error());
        }
        for item in fs::read_dir(dir).map_err(|_| workspace_error())? {
            let entry = item.map_err(|_| workspace_error())?;
            let meta = fs::symlink_metadata(entry.path()).map_err(|_| workspace_error())?;
            if reparse(&meta) {
                return Err(workspace_error());
            }
            if meta.is_dir() {
                directories.push(entry.path());
            } else if !meta.is_file() {
                return Err(workspace_error());
            }
        }
    }
    Ok(())
}
fn valid_oid(oid: &str) -> bool {
    oid.len() == 40
        && oid
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn oid(bytes: Vec<u8>) -> Result<String> {
    let oid = text(bytes)?;
    if valid_oid(&oid) {
        Ok(oid)
    } else {
        Err(workspace_error())
    }
}
fn text(bytes: Vec<u8>) -> Result<String> {
    Ok(String::from_utf8(bytes)
        .map_err(|_| workspace_error())?
        .trim_end()
        .into())
}
fn fold(path: &str) -> String {
    path.nfc()
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .nfc()
        .collect()
}
fn workspace_error() -> Error {
    Error::new("GIT_WORKSPACE_INVALID")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::{files::Destination, hex};
    use sha2::{Digest, Sha256};

    fn settings(remote: String) -> Settings {
        Settings {
            remote,
            branch: "main".into(),
            author_name: "Fixture Author".into(),
            author_email: "fixture@example.test".into(),
            auth: "https".into(),
            allow_empty: true,
        }
    }

    #[test]
    fn rejects_embedded_credentials_and_unsafe_refs() {
        for remote in [
            "https://token@github.com/org/repo.git",
            "https://github.com/org/repo.git?token=hidden",
            "https://github.com/org/n%2Fo.git",
            "file:///some/path",
            "ext::sh",
            "https://github.com:443/org/repo.git",
            "https://github.com/org/../repo.git",
        ] {
            assert_eq!(
                settings(remote.into()).validate().err().unwrap().code,
                "GIT_REMOTE_INVALID"
            );
        }
        for branch in [
            "--all",
            "HEAD",
            "refs/heads/main",
            "branch:other",
            "../main",
            "feature/.lock",
        ] {
            let mut options = settings("https://github.com/org/repo".into());
            options.branch = branch.into();
            assert_eq!(options.validate().err().unwrap().code, "GIT_BRANCH_INVALID");
        }
    }

    #[tokio::test]
    async fn bare_git_reviews_publishes_preserves_tree_and_rejects_stale_push() {
        let scratch = tempfile::tempdir().unwrap();
        let parent = fs::canonicalize(scratch.path()).unwrap();
        let remote = parent.join("remote.git");
        let first = parent.join("first.git");
        let second = parent.join("second.git");
        let downloads = parent.join("downloads");
        for directory in [&remote, &first, &second, &downloads] {
            fs::create_dir(directory).unwrap();
        }
        let bin = git_binary().unwrap();
        let remote_path = format!("file://{}", remote.to_str().unwrap());
        let mk = |root: PathBuf| Workspace {
            bin: bin.clone(),
            root,
            settings: settings(remote_path.clone()),
            local_remote: true,
        };
        mk(remote.clone()).initialize().await.unwrap();
        let first = mk(first);
        first.initialize().await.unwrap();
        let second = mk(second);
        second.initialize().await.unwrap();
        let destination = Destination::pick(&downloads, &first.root).unwrap();
        let test_data = |name: &str, contents: &[u8]| {
            let dir = downloads.join("files");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(name), contents).unwrap();
            let fingerprint = hex(&Sha256::digest(name.as_bytes()));
            SavedFile {
                id: id(),
                fingerprint,
                destination: destination.clone(),
                directory: "files".into(),
                filename: name.into(),
                bytes: contents.len() as u64,
                sha256: hex(&Sha256::digest(contents)),
            }
        };
        let base = first.fetch().await.unwrap();
        assert!(base.is_none());
        let one = test_data("one.txt", b"first");
        let two = test_data("two.txt", b"second");
        let stale = test_data("stale.txt", b"stale");
        let changes = first.changes(None, vec![one.clone()]).await.unwrap();
        assert_eq!(changes[0].state, "add");
        let id1 = id();
        let initial = first.commit(None, &changes, &id1).await.unwrap();
        first.verify_commit(&id1, &initial).await.unwrap();
        first.push(&initial, None).await.unwrap();
        assert_eq!(
            first.remote_state().await.unwrap().0.as_deref(),
            Some(initial.as_str())
        );

        let prior = second.fetch().await.unwrap();
        let plan = second.changes(prior.as_deref(), vec![stale]).await.unwrap();
        let stale_commit = second.commit(prior.as_deref(), &plan, &id()).await.unwrap();
        let base = first.fetch().await.unwrap();
        let changes = first
            .changes(base.as_deref(), vec![one.clone(), two.clone()])
            .await
            .unwrap();
        assert_eq!(changes[0].state, "same");
        assert_eq!(changes[1].state, "add");
        let next = first
            .commit(base.as_deref(), &changes, &id())
            .await
            .unwrap();
        first.push(&next, base.as_deref()).await.unwrap();
        assert!(second.push(&stale_commit, prior.as_deref()).await.is_err());
        let base = second.fetch().await.unwrap();
        assert_eq!(base.as_deref(), Some(next.as_str()));
        let preserved = second
            .changes(base.as_deref(), vec![one, two])
            .await
            .unwrap();
        assert!(preserved.iter().all(|file| file.state == "same"));
        let remote_workspace = mk(remote);
        run(
            remote_workspace.local_command().unwrap(),
            &["update-ref", "-d", "refs/heads/main"],
            None,
            false,
            "GIT_WORKSPACE_INVALID",
        )
        .await
        .unwrap();
        assert!(first.push(&next, Some(&initial)).await.is_err());
        assert_eq!(first.remote_state().await.unwrap(), (None, true));
    }
}
