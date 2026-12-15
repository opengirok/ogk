use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use ogk_core::{
    integrations::portal::{self, FileSource, Session},
    preview::{Error, PlanFile, Result},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use tokio::io::AsyncWriteExt;
use unicode_normalization::UnicodeNormalization;

use super::{digest, hex, id};

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub folder_ref: String,
    pub path: PathBuf,
    device: u64,
    inode: u64,
}

impl Destination {
    pub fn pick(path: &Path, app_root: &Path) -> Result<Self> {
        let path = fs::canonicalize(path).map_err(io_error)?;
        let app_root = fs::canonicalize(app_root).map_err(io_error)?;
        if path.starts_with(&app_root) || app_root.starts_with(&path) {
            return Err(Error::new("PATH_DENIED"));
        }
        let root = Dir::open_ambient_dir(&path, ambient_authority()).map_err(io_error)?;
        let meta = root.dir_metadata().map_err(io_error)?;
        reject_link(&meta)?;
        Ok(Self {
            folder_ref: id(),
            path,
            device: meta.dev(),
            inode: meta.ino(),
        })
    }

    fn root(&self) -> Result<Dir> {
        if fs::canonicalize(&self.path).map_err(io_error)? != self.path {
            return Err(Error::new("PATH_DENIED"));
        }
        let root = Dir::open_ambient_dir(&self.path, ambient_authority()).map_err(io_error)?;
        let meta = root.dir_metadata().map_err(io_error)?;
        reject_link(&meta)?;
        if meta.dev() != self.device || meta.ino() != self.inode {
            return Err(Error::new("PATH_DENIED"));
        }
        Ok(root)
    }

    fn directory(&self, name: &str, create: bool) -> Result<Dir> {
        let root = self.root()?;
        if !portable(name) {
            return Err(Error::new("PATH_DENIED"));
        }
        if create {
            match root.create_dir(name) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(io_error(error)),
            }
        }
        let dir = root.open_dir_nofollow(name).map_err(io_error)?;
        reject_link(&dir.dir_metadata().map_err(io_error)?)?;
        Ok(dir)
    }

    pub fn keep_reference(&mut self, previous: &Self) {
        if (self.path.as_path(), self.device, self.inode)
            == (previous.path.as_path(), previous.device, previous.inode)
        {
            self.folder_ref.clone_from(&previous.folder_ref);
        }
    }

    pub fn display(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }
}

#[derive(Clone)]
pub struct PlannedFile {
    pub display: PlanFile,
    pub directory: String,
    pub filename: String,
    pub fingerprint: String,
    pub source: FileSource,
}

impl PlannedFile {
    pub fn new(
        file: &portal::FileSource,
        account: &str,
        number: &str,
        dept: &str,
        date: &str,
        title: &str,
        agency: &str,
        registration: &str,
    ) -> Result<Self> {
        if !portable(&file.name) {
            return Err(Error::new("ATTACHMENT_NAME_INVALID"));
        }
        let fingerprint = digest(&[account, number, dept, &file.upload, &file.sequence]);
        let directory = format!("{} {}", clean(date, 12), clean(title, 74));
        let (stem, extension) = file
            .name
            .rsplit_once('.')
            .filter(|(_, ext)| {
                !ext.is_empty() && ext.len() <= 16 && ext.bytes().all(|b| b.is_ascii_alphanumeric())
            })
            .map_or((file.name.as_str(), String::new()), |(stem, ext)| {
                (stem, format!(".{ext}"))
            });
        let filename = format!(
            "{} {} {}-{}{}",
            clean(number, 28),
            clean(agency, 40),
            clean(stem, 76),
            &fingerprint[..16],
            extension
        );
        Ok(Self {
            display: PlanFile {
                id: fingerprint.clone(),
                name: format!("{directory}/{filename}"),
                bytes: file.bytes as i64,
                agency: agency.into(),
                registration_number: registration.into(),
            },
            directory,
            filename,
            fingerprint,
            source: file.clone(),
        })
    }

    pub fn existing(&self, destination: &Destination) -> Result<bool> {
        let root = destination.root()?;
        match root.symlink_metadata(&self.directory) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(io_error(error)),
            Ok(meta) => reject_link(&meta)?,
        }
        let directory = destination.directory(&self.directory, false)?;
        match directory.symlink_metadata(&self.filename) {
            Ok(meta) => {
                reject_link(&meta)?;
                Ok(true)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(io_error(error)),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedFile {
    pub id: String,
    pub fingerprint: String,
    pub destination: Destination,
    pub directory: String,
    pub filename: String,
    pub bytes: u64,
    pub sha256: String,
}

impl SavedFile {
    pub fn verified(&self, copy: bool) -> Result<Option<fs::File>> {
        if !portable(&self.filename) {
            return Err(Error::new("PATH_DENIED"));
        }
        let dir = self.destination.directory(&self.directory, false)?;
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK);
        }
        let mut file = dir.open_with(&self.filename, &options).map_err(io_error)?;
        let metadata = file.metadata().map_err(io_error)?;
        reject_link(&metadata)?;
        if !metadata.is_file() || metadata.len() != self.bytes {
            return Err(Error::new("FILE_CHANGED"));
        }
        let mut tmp = copy
            .then(tempfile::tempfile)
            .transpose()
            .map_err(io_error)?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; 64 * 1024];
        let mut count = 0;
        loop {
            let read = file.read(&mut buffer).map_err(io_error)?;
            if read == 0 {
                break;
            }
            count += read as u64;
            if count > self.bytes {
                return Err(Error::new("FILE_CHANGED"));
            }
            hash.update(&buffer[..read]);
            if let Some(tmp) = &mut tmp {
                tmp.write_all(&buffer[..read]).map_err(io_error)?;
            }
        }
        if count != self.bytes || hex(&hash.finalize()) != self.sha256 {
            return Err(Error::new("FILE_CHANGED"));
        }
        if let Some(tmp) = &mut tmp {
            tmp.seek(SeekFrom::Start(0)).map_err(io_error)?;
        }
        Ok(tmp)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TemporaryFile {
    name: String,
    device: u64,
    inode: u64,
}

impl TemporaryFile {
    fn belongs_to(&self, directory: &Dir, name: &str) -> bool {
        if !portable(name) {
            return false;
        }
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK);
        }
        directory
            .open_with(name, &options)
            .and_then(|file| file.metadata())
            .is_ok_and(|meta| {
                meta.is_file()
                    && reject_link(&meta).is_ok()
                    && meta.dev() == self.device
                    && meta.ino() == self.inode
            })
    }

    fn clean(&self, directory: &Dir) {
        if self.name.starts_with(".ogk-")
            && self.name.ends_with(".partial")
            && self.belongs_to(directory, &self.name)
        {
            let _ = directory.remove_file(&self.name);
        }
    }

    pub fn recover(&self, saved: &SavedFile, ready: bool) -> bool {
        let Ok(directory) = saved.destination.directory(&saved.directory, false) else {
            return false;
        };
        let installed =
            ready && self.belongs_to(&directory, &saved.filename) && saved.verified(false).is_ok();
        self.clean(&directory);
        installed
    }
}

pub struct Staged {
    directory: Dir,
    pub temporary: TemporaryFile,
    pub saved: SavedFile,
}

impl Staged {
    pub fn finish(&self) -> Result<()> {
        let current = self
            .saved
            .destination
            .directory(&self.saved.directory, false)?;
        let a = self.directory.dir_metadata().map_err(io_error)?;
        let b = current.dir_metadata().map_err(io_error)?;
        if a.dev() != b.dev()
            || a.ino() != b.ino()
            || !self
                .temporary
                .belongs_to(&self.directory, &self.temporary.name)
        {
            return Err(Error::new("PATH_DENIED"));
        }
        self.directory
            .hard_link(&self.temporary.name, &self.directory, &self.saved.filename)
            .map_err(io_error)?;
        if !self
            .temporary
            .belongs_to(&self.directory, &self.saved.filename)
        {
            return Err(Error::new("PATH_DENIED"));
        }
        #[cfg(unix)]
        self.directory
            .open(".")
            .map_err(io_error)?
            .into_std()
            .sync_all()
            .map_err(io_error)?;
        Ok(())
    }
}
impl Drop for Staged {
    fn drop(&mut self) {
        self.temporary.clean(&self.directory);
    }
}

pub fn stage(destination: Destination, planned: PlannedFile) -> Result<(Staged, fs::File)> {
    let directory = destination.directory(&planned.directory, true)?;
    let name = format!(".ogk-{}.partial", id());
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = directory.open_with(&name, &options).map_err(io_error)?;
    let meta = file.metadata().map_err(io_error)?;
    let temporary = TemporaryFile {
        name,
        device: meta.dev(),
        inode: meta.ino(),
    };
    let saved = SavedFile {
        id: id(),
        fingerprint: planned.fingerprint,
        destination,
        directory: planned.directory,
        filename: planned.filename,
        bytes: planned.source.bytes,
        sha256: String::new(),
    };
    Ok((
        Staged {
            directory,
            temporary,
            saved,
        },
        file.into_std(),
    ))
}

pub async fn download(
    session: &Session,
    source: &FileSource,
    mut stage: Staged,
    output: fs::File,
) -> Result<Staged> {
    let mut response = session.download(source).await?;
    let mut output = tokio::fs::File::from_std(output);
    let expected = source.bytes;
    let mut hash = Sha256::new();
    let mut count = 0;
    let mut prefix = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        let bytes = chunk.as_ref();
        if prefix.len() < 64 {
            prefix.extend_from_slice(&bytes[..bytes.len().min(64 - prefix.len())]);
            if portal::looks_html(&prefix) {
                return Err(Error::new("ATTACHMENT_INVALID"));
            }
        }
        count += bytes.len() as u64;
        if count > expected {
            return Err(Error::new("ATTACHMENT_LENGTH"));
        }
        output.write_all(bytes).await.map_err(io_error)?;
        hash.update(bytes);
    }
    if count != expected {
        return Err(Error::new("ATTACHMENT_LENGTH"));
    }
    output.sync_all().await.map_err(io_error)?;
    drop(output);
    stage.saved.sha256 = hex(&hash.finalize());
    Ok(stage)
}

fn portable(name: &str) -> bool {
    let lower = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.eq_ignore_ascii_case(".git")
        && !name.ends_with(['.', ' '])
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
        })
        && !matches!(
            lower.as_str(),
            "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
        )
        && !["com", "lpt"].iter().any(|prefix| {
            lower.strip_prefix(prefix).is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

fn clean(text: &str, bytes: usize) -> String {
    let mut out = String::new();
    for ch in text.trim().nfc() {
        if out.len() + ch.len_utf8() > bytes {
            break;
        }
        out.push(
            if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
            {
                '_'
            } else {
                ch
            },
        );
    }
    let cleaned = out.trim_matches([' ', '.']);
    if portable(cleaned) {
        cleaned.to_owned()
    } else {
        "_".into()
    }
}

fn reject_link(meta: &cap_std::fs::Metadata) -> Result<()> {
    if meta.file_type().is_symlink() {
        return Err(Error::new("PATH_DENIED"));
    }
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt as WindowsMetadataExt;
        if WindowsMetadataExt::file_attributes(meta) & 0x400 != 0 {
            return Err(Error::new("PATH_DENIED"));
        }
    }
    Ok(())
}

fn io_error(error: io::Error) -> Error {
    Error::new(match error.kind() {
        io::ErrorKind::AlreadyExists => "NAME_COLLISION",
        io::ErrorKind::StorageFull => "DISK_FULL",
        _ => "PATH_DENIED",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> FileSource {
        FileSource {
            name: name.into(),
            bytes: 4,
            upload: "fixture".into(),
            sequence: "1".into(),
        }
    }

    #[test]
    fn blocks_unsafe_components_and_detects_folder_replacement() {
        let scratch = tempfile::tempdir().unwrap();
        let app = scratch.path().join("app");
        let folder = scratch.path().join("folder");
        fs::create_dir(&app).unwrap();
        fs::create_dir(&folder).unwrap();
        let destination = Destination::pick(&folder, &app).unwrap();
        for filename in [
            "../secret",
            "C:secret",
            "..\\secret",
            "CON.txt",
            ".git",
            "file.",
        ] {
            let result = PlannedFile::new(
                &fixture(filename),
                "account",
                "1",
                "2",
                "2026-12-15",
                "제목",
                "기관",
                "3",
            );
            assert_eq!(result.err().unwrap().code, "ATTACHMENT_NAME_INVALID");
        }
        let valid = PlannedFile::new(
            &fixture("첨부.txt"),
            "account",
            "1",
            "2",
            "2026-12-15",
            "../제목",
            "기관",
            "3",
        )
        .unwrap();
        assert!(valid.filename.ends_with(".txt"));
        assert!(!valid.existing(&destination).unwrap());
        fs::rename(&folder, scratch.path().join("old")).unwrap();
        fs::create_dir(&folder).unwrap();
        assert_eq!(
            valid.existing(&destination).unwrap_err().code,
            "PATH_DENIED"
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_child_without_modifying_target() {
        let scratch = tempfile::tempdir().unwrap();
        let app = scratch.path().join("app");
        let folder = scratch.path().join("folder");
        let outside = scratch.path().join("outside");
        for directory in [&app, &folder, &outside] {
            fs::create_dir(directory).unwrap();
        }
        let destination = Destination::pick(&folder, &app).unwrap();
        let valid = PlannedFile::new(
            &fixture("첨부.txt"),
            "account",
            "1",
            "2",
            "2026-12-15",
            "title",
            "agency",
            "3",
        )
        .unwrap();
        std::os::unix::fs::symlink(&outside, folder.join(&valid.directory)).unwrap();
        assert_eq!(
            valid.existing(&destination).unwrap_err().code,
            "PATH_DENIED"
        );
        assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
    }
    #[test]
    fn stages_without_overwrite_and_recovery_checks_the_installed_inode() {
        let scratch = tempfile::tempdir().unwrap();
        let app = scratch.path().join("app");
        let folder = scratch.path().join("folder");
        fs::create_dir(&app).unwrap();
        fs::create_dir(&folder).unwrap();
        let destination = Destination::pick(&folder, &app).unwrap();
        let target = PlannedFile::new(
            &fixture("바이트.txt"),
            "account",
            "1",
            "2",
            "2026-12-15",
            "title",
            "agency",
            "3",
        )
        .unwrap();
        let (mut staged, mut output) = stage(destination.clone(), target.clone()).unwrap();
        output.write_all(b"data").unwrap();
        output.sync_all().unwrap();
        drop(output);
        staged.saved.sha256 = hex(&Sha256::digest(b"data"));
        let final_path = folder.join(&target.directory).join(&target.filename);
        fs::write(&final_path, b"data").unwrap();
        assert_eq!(staged.finish().unwrap_err().code, "NAME_COLLISION");
        assert!(!staged.temporary.recover(&staged.saved, true));
        assert_eq!(fs::read(&final_path).unwrap(), b"data");
        fs::remove_file(&final_path).unwrap();
        let (mut staged, mut output) = stage(destination, target).unwrap();
        output.write_all(b"data").unwrap();
        output.sync_all().unwrap();
        drop(output);
        staged.saved.sha256 = hex(&Sha256::digest(b"data"));
        staged.finish().unwrap();
        assert!(staged.temporary.recover(&staged.saved, true));
        assert_eq!(fs::read(&final_path).unwrap(), b"data");
    }
}
