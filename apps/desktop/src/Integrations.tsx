import {
  useEffect,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { Badge, bytes, Modal } from "./components";
import { errorCode, errorText, requestKey } from "./errors";
import type {
  Bootstrap,
  Challenge,
  DbPlan,
  GitCheck,
  GitPlan,
  GitSettings,
  GitTools,
  IntegrationsApi,
  Mode,
  Settings as SettingsData,
} from "./api/integrations";
import type { Job, Owner } from "./api/types";
import migration from "../../../docs/migrations/ogk_bills_v1.sql?raw";

export type Section = "portal" | "folder" | "db" | "git";
type SettingsAccount = NonNullable<SettingsData["account"]>;

function value(form: HTMLFormElement, name: string) {
  return (form.elements.namedItem(name) as HTMLInputElement).value;
}
function checked(form: HTMLFormElement, name: string) {
  return (
    (form.elements.namedItem(name) as HTMLInputElement | null)?.checked ?? false
  );
}
function erase(form: HTMLFormElement, ...names: string[]) {
  for (const name of names) {
    const field = form.elements.namedItem(name);
    if (field instanceof HTMLInputElement) field.value = "";
  }
}
function composing(event: KeyboardEvent<HTMLFormElement>) {
  if (
    event.key === "Enter" &&
    (event.nativeEvent.isComposing || event.keyCode === 229)
  )
    event.preventDefault();
}
function Button({
  children,
  onClick,
  disabled,
}: {
  children: ReactNode;
  onClick: () => void;
  disabled?: boolean;
}) {
  return (
    <button type="button" className="btn" onClick={onClick} disabled={disabled}>
      {children}
    </button>
  );
}
function ErrorLine({ message }: { message: string }) {
  return message ? (
    <p className="alert" role="alert">
      {message}
    </p>
  ) : null;
}
function stamp(value?: string) {
  return value ? new Date(value).toLocaleString("ko-KR") : "";
}
function blob(media: Challenge) {
  return URL.createObjectURL(
    new Blob([Uint8Array.from(media.bytes)], { type: media.mime }),
  );
}

export function SettingsPanel({
  api,
  accountId,
  mode,
  section,
  close,
  changed,
}: {
  api: IntegrationsApi;
  accountId: string;
  mode: Mode;
  section: Section;
  close: () => void;
  changed: (
    info: Bootstrap | "reload" | "rename",
    query?: boolean,
  ) => Promise<void>;
}) {
  const [settings, setSettings] = useState<SettingsData | null>(null);
  const [login, setLogin] = useState<"add" | "reauth" | "saved" | null>(null);
  const [working, setWorking] = useState(false);
  const [message, setMessage] = useState("");
  const [confirm, setConfirm] = useState(false);
  const refs = useRef<Partial<Record<Section, HTMLElement>>>({});
  const persisted = settings?.account;
  const active =
    mode === "live" && persisted?.id === accountId ? persisted : null;

  async function refresh() {
    setSettings(
      await api.settings({
        ...(accountId && mode === "live" ? { accountId } : {}),
      }),
    );
  }
  useEffect(() => {
    let active = true;
    api
      .settings({ ...(accountId && mode === "live" ? { accountId } : {}) })
      .then((data) => {
        if (active) setSettings(data);
      })
      .catch((error) => {
        if (active) setMessage(errorText(error));
      });
    return () => {
      active = false;
    };
  }, [api, accountId, mode]);
  useEffect(() => {
    refs.current[section]?.scrollIntoView({ block: "nearest" });
  }, [section, settings?.account?.id]);

  async function run(action: () => Promise<void>) {
    if (working) return;
    setWorking(true);
    setMessage("");
    try {
      await action();
    } catch (error) {
      setMessage(errorText(error));
    } finally {
      setWorking(false);
    }
  }

  return (
    <Modal title="계정 및 연동" close={close}>
      <div className="settings-stack" aria-busy={working}>
        <ErrorLine message={message} />
        {working && <p role="status">설정을 확인하는 중…</p>}
        {!settings && !message && <p role="status">계정 정보를 읽는 중…</p>}
        <section
          className="connection-section"
          ref={(el) => {
            if (el) refs.current.portal = el;
          }}
        >
          <div className="between wrap">
            <h3>정보공개포털</h3>
            <Badge tone={active?.authenticated ? "open" : "pending"}>
              {active?.authenticated
                ? "로그인됨"
                : active
                  ? "로그인 필요"
                  : "조직 선택"}
            </Badge>
          </div>
          {active?.portalCheckedAt && (
            <p className="muted">최근 로그인 {stamp(active.portalCheckedAt)}</p>
          )}
          <div className="actions wrap">
            <Button disabled={working} onClick={() => setLogin("add")}>
              계정 추가
            </Button>
            {active?.remembered && (
              <Button disabled={working} onClick={() => setLogin("saved")}>
                저장한 정보로 로그인
              </Button>
            )}
            {active && (
              <Button disabled={working} onClick={() => setLogin("reauth")}>
                다시 로그인
              </Button>
            )}
          </div>
          {!!settings?.accounts.length && (
            <label className="field">
              설정할 조직
              <select
                disabled={working}
                value={active?.id ?? ""}
                onChange={(event) => {
                  const id = event.target.value;
                  if (id)
                    void run(async () => {
                      setLogin(null);
                      setConfirm(false);
                      await changed(
                        await api.activate({ mode: "live", accountId: id }),
                      );
                    });
                }}
              >
                <option value="" disabled>
                  조직 선택
                </option>
                {settings.accounts.map((account) => (
                  <option key={account.id} value={account.id}>
                    {account.name}
                  </option>
                ))}
              </select>
            </label>
          )}
          {active && (
            <>
              <form
                className="actions wrap"
                key={active.id + active.name}
                onKeyDown={composing}
                onSubmit={(event) => {
                  event.preventDefault();
                  const name = value(event.currentTarget, "alias");
                  void run(async () => {
                    setSettings(await api.updateAccount({ accountId, name }));
                    await changed("rename");
                  });
                }}
              >
                <label className="field fill">
                  조직 별칭
                  <input
                    name="alias"
                    defaultValue={active.name}
                    maxLength={80}
                    required
                  />
                </label>
                <button className="btn" disabled={working}>
                  별칭 저장
                </button>
              </form>
              <div className="actions wrap">
                <Button
                  disabled={working || settings?.defaultAccountId === accountId}
                  onClick={() =>
                    void run(async () => {
                      setSettings(
                        await api.updateAccount({
                          accountId,
                          makeDefault: true,
                        }),
                      );
                    })
                  }
                >
                  {settings?.defaultAccountId === accountId
                    ? "기본 계정"
                    : "기본 계정으로 지정"}
                </Button>
                {(active.authenticated || active.remembered) && (
                  <Button
                    disabled={working}
                    onClick={() =>
                      void run(async () => {
                        const result = await api.logout({ accountId });
                        setSettings(result);
                        if (result.warning)
                          setMessage(errorText({ code: result.warning }));
                        await changed("reload");
                      })
                    }
                  >
                    포털 로그아웃
                  </Button>
                )}
                <Button disabled={working} onClick={() => setConfirm(!confirm)}>
                  계정 연결 해제
                </Button>
              </div>
              <details>
                <summary>계정 식별자 보기</summary>
                <code className="selectable">{active.id}</code>
              </details>
              {confirm && (
                <div className="note stack">
                  <p>
                    이 기기의 계정 설정, 로그인 정보, 작업 기록을 삭제합니다.
                    받은 파일, Supabase 행, Git 커밋은 보관됩니다. 다시 추가하면
                    새 계정 식별자가 발급됩니다.
                  </p>
                  <div className="actions">
                    <Button
                      disabled={working}
                      onClick={() => setConfirm(false)}
                    >
                      취소
                    </Button>
                    <Button
                      disabled={working}
                      onClick={() =>
                        void run(async () => {
                          const result = await api.disconnect({
                            accountId,
                            confirmed: true,
                          });
                          setConfirm(false);
                          setSettings(result);
                          if (result.warning)
                            setMessage(errorText({ code: result.warning }));
                          await changed("reload");
                        })
                      }
                    >
                      설정과 기록 삭제
                    </Button>
                  </div>
                </div>
              )}
            </>
          )}
        </section>
        {active && (
          <>
            <section
              className="connection-section"
              ref={(el) => {
                if (el) refs.current.folder = el;
              }}
            >
              <div className="between wrap">
                <h3>저장 폴더</h3>
                <Badge tone={active.folder ? "open" : "pending"}>
                  {active.folder ? "선택됨" : "미설정"}
                </Badge>
              </div>
              {active.folder && (
                <p className="selectable">{active.folder.displayPath}</p>
              )}
              <p className="muted">
                저장 경로, 파일명과 Git 작성자 정보는 이 기기에 남습니다.
              </p>
              <Button
                disabled={working}
                onClick={() =>
                  void run(async () => {
                    if (await api.pickFolder({ accountId })) await refresh();
                  })
                }
              >
                {active.folder ? "폴더 변경" : "폴더 선택"}
              </Button>
            </section>
            <DbSettings
              key={"db-" + accountId}
              api={api}
              account={active}
              refresh={refresh}
              sectionRef={(el) => {
                if (el) refs.current.db = el;
              }}
            />
            <GitSettingsPanel
              key={"git-" + accountId}
              api={api}
              account={active}
              refresh={refresh}
              sectionRef={(el) => {
                if (el) refs.current.git = el;
              }}
            />
          </>
        )}
        {settings && (mode === "live" || settings.vaultCleanupPending) && (
          <div className="actions wrap">
            {mode === "live" && (
              <Button
                disabled={working}
                onClick={() =>
                  void run(async () => {
                    await changed(await api.activate({ mode: "fixture" }));
                    close();
                  })
                }
              >
                예시로 돌아가기
              </Button>
            )}
            {settings.vaultCleanupPending && (
              <Button
                disabled={working}
                onClick={() =>
                  void run(async () => {
                    await api.cleanVault();
                    await refresh();
                    setMessage("보안 저장소 정리를 완료했습니다.");
                  })
                }
              >
                보안 저장소 정리 다시 시도
              </Button>
            )}
          </div>
        )}
      </div>
      {login && (
        <PortalLogin
          api={api}
          account={login === "add" ? null : active}
          saved={login === "saved"}
          close={() => setLogin(null)}
          success={async () => {
            setLogin(null);
            await changed("reload", true);
            close();
          }}
        />
      )}
    </Modal>
  );
}

function PortalLogin({
  api,
  account,
  saved,
  close,
  success,
}: {
  api: IntegrationsApi;
  account: SettingsAccount | null;
  saved: boolean;
  close: () => void;
  success: () => Promise<void>;
}) {
  const [image, setImage] = useState("");
  const [audio, setAudio] = useState("");
  const [working, setWorking] = useState(true);
  const [message, setMessage] = useState("");
  const [remember, setRemember] = useState(false);
  const challenge = useRef("");
  const imageRef = useRef("");
  const audioRef = useRef("");
  const mounted = useRef(false);
  const captchaInput = useRef<HTMLInputElement>(null);
  const accountId = account?.id;

  async function load(action: "new" | "refresh" | "audio") {
    const result = await api.challenge({
      accountId,
      challengeId: challenge.current || undefined,
      action,
    });
    if (!result) return;
    if (!mounted.current) {
      if (action !== "audio")
        void api
          .challenge({
            accountId,
            challengeId: result.challengeId,
            action: "cancel",
          })
          .catch(() => {});
      return;
    }
    if (action === "audio") {
      URL.revokeObjectURL(audioRef.current);
      audioRef.current = blob(result);
      setAudio(audioRef.current);
    } else {
      challenge.current = result.challengeId;
      URL.revokeObjectURL(imageRef.current);
      URL.revokeObjectURL(audioRef.current);
      imageRef.current = blob(result);
      audioRef.current = "";
      setImage(imageRef.current);
      setAudio("");
      if (captchaInput.current) captchaInput.current.value = "";
    }
  }

  useEffect(() => {
    mounted.current = true;
    void load("new")
      .catch((error) => {
        if (mounted.current) setMessage(errorText(error));
      })
      .finally(() => {
        if (mounted.current) setWorking(false);
      });
    return () => {
      mounted.current = false;
      URL.revokeObjectURL(imageRef.current);
      URL.revokeObjectURL(audioRef.current);
      if (challenge.current)
        void api
          .challenge({
            accountId,
            challengeId: challenge.current,
            action: "cancel",
          })
          .catch(() => {});
    };
  }, [api, accountId]);

  async function requestMedia(action: "refresh" | "audio") {
    setWorking(true);
    setMessage("");
    if (action === "refresh") {
      setImage("");
      setAudio("");
      if (captchaInput.current) captchaInput.current.value = "";
    }
    try {
      await load(action);
    } catch (error) {
      setMessage(errorText(error));
    } finally {
      if (mounted.current) {
        setWorking(false);
        if (action === "refresh")
          requestAnimationFrame(() => captchaInput.current?.focus());
      }
    }
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (working || !challenge.current) return;
    const form = event.currentTarget;
    const name = account ? "" : value(form, "name").trim();
    const login = saved ? "" : value(form, "login").trim();
    const password = saved ? "" : value(form, "password");
    const answer = {
      captcha: value(form, "captcha"),
      challengeId: challenge.current,
      idempotencyKey: requestKey(),
    };
    erase(form, "password", "captcha");
    setMessage("");
    setWorking(true);
    try {
      if (!accountId)
        await api.connect({ ...answer, name, login, password, remember });
      else if (saved)
        await api.reauth({ ...answer, accountId, useSaved: true });
      else
        await api.reauth({
          ...answer,
          accountId,
          useSaved: false,
          login,
          password,
          remember,
        });
      if (mounted.current) await success();
    } catch (error) {
      if (!mounted.current) return;
      challenge.current = "";
      setImage("");
      setAudio("");
      setMessage(errorText(error));
      if (errorCode(error) === "CAPTCHA_INVALID") {
        try {
          await load("refresh");
        } catch (error) {
          setMessage(errorText(error));
        }
        requestAnimationFrame(() => captchaInput.current?.focus());
      }
    } finally {
      if (mounted.current) setWorking(false);
    }
  }

  return (
    <Modal
      title={
        account
          ? saved
            ? "저장한 정보로 로그인"
            : "정보공개포털 다시 로그인"
          : "정보공개포털 계정 추가"
      }
      close={close}
    >
      <form
        className="stack integration-form"
        onSubmit={(event) => void submit(event)}
        onKeyDown={composing}
        aria-busy={working}
        autoComplete="off"
      >
        {!account && (
          <label className="field">
            조직 별칭
            <input name="name" required maxLength={80} />
          </label>
        )}
        {!saved && (
          <>
            <label className="field">
              포털 아이디
              <input
                name="login"
                required
                maxLength={256}
                autoCapitalize="none"
                spellCheck={false}
              />
            </label>
            <label className="field">
              비밀번호
              <input
                name="password"
                type="password"
                maxLength={4096}
                required
                autoComplete="off"
              />
            </label>
          </>
        )}
        <div className="captcha">
          {image && <img src={image} alt="정보공개포털 보안문자 이미지" />}
          <div className="actions wrap">
            <Button
              disabled={working}
              onClick={() => void requestMedia("refresh")}
            >
              새 이미지
            </Button>
            <Button
              disabled={working || !image}
              onClick={() => void requestMedia("audio")}
            >
              음성 듣기
            </Button>
          </div>
          {audio && (
            <audio src={audio} controls autoPlay aria-label="보안문자 음성" />
          )}
        </div>
        <label className="field">
          보안문자 6자리
          <input
            ref={captchaInput}
            name="captcha"
            required
            minLength={6}
            maxLength={6}
            pattern="[A-Za-z0-9]{6}"
            autoCapitalize="none"
            autoComplete="off"
            spellCheck={false}
          />
        </label>
        {!saved && (
          <label className="option">
            <input
              type="checkbox"
              checked={remember}
              onChange={(event) => setRemember(event.target.checked)}
            />
            이 기기에 로그인 정보 저장
          </label>
        )}
        {working && <p role="status">정보공개포털에 연결하는 중…</p>}
        <ErrorLine message={message} />
        <div className="actions wrap">
          <Button onClick={close}>
            취소
          </Button>
          <button className="btn primary" disabled={working || !image}>
            {account ? "로그인 확인" : "로그인 확인 후 추가"}
          </button>
        </div>
      </form>
    </Modal>
  );
}

function DbSettings({
  api,
  account,
  refresh,
  sectionRef,
}: {
  api: IntegrationsApi;
  account: SettingsAccount;
  refresh: () => Promise<void>;
  sectionRef: (el: HTMLElement | null) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [schema, setSchema] = useState(false);
  const db = account.db;
  const accountId = account.id;
  async function run(action: () => Promise<void>) {
    setBusy(true);
    setMessage("");
    try {
      await action();
      await refresh();
    } catch (error) {
      setMessage(errorText(error));
      if (errorCode(error) === "DB_SCHEMA_MISMATCH") setSchema(true);
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="connection-section" ref={sectionRef} aria-busy={busy}>
      <div className="between wrap">
        <h3>Supabase</h3>
        <Badge tone={db.state === "connected" ? "open" : "pending"}>
          {
            {
              disconnected: "미연결",
              saved: "저장된 로그인 있음",
              needsAuth: "로그인 필요",
              connected: "조회 연결 확인",
            }[db.state]
          }
        </Badge>
      </div>
      {db.checkedAt && (
        <p className="muted">최근 조회 확인 {stamp(db.checkedAt)}</p>
      )}
      <form
        className="integration-form"
        onKeyDown={composing}
        autoComplete="off"
        onSubmit={(event) => {
          event.preventDefault();
          const form = event.currentTarget;
          const input = {
            accountId,
            projectUrl: value(form, "project").trim(),
            publishableKey: value(form, "key"),
            email: value(form, "email").trim(),
            password: value(form, "password"),
            remember: checked(form, "remember"),
          };
          erase(form, "key", "password");
          void run(async () => {
            await api.dbConnect(input);
          });
        }}
      >
        <label className="field">
          프로젝트 URL
          <input
            name="project"
            type="url"
            placeholder="https://프로젝트.supabase.co"
            defaultValue={db.host ? "https://" + db.host : ""}
            required
          />
        </label>
        <label className="field">
          Publishable key
          <input
            name="key"
            type="password"
            required
            maxLength={256}
            placeholder="sb_publishable_…"
          />
        </label>
        <label className="field">
          Supabase 사용자 이메일
          <input name="email" type="email" defaultValue={db.email} required />
        </label>
        <label className="field">
          Supabase 사용자 비밀번호
          <input name="password" type="password" required maxLength={4096} />
        </label>
        <label className="option">
          <input name="remember" type="checkbox" />이 기기에 연결 정보 저장
        </label>
        <div className="actions wrap">
          <button className="btn primary" disabled={busy}>
            로그인 및 연결 확인
          </button>
          {db.host && (
            <>
              <Button
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    await api.dbCheck({ accountId });
                  })
                }
              >
                조회 연결 확인
              </Button>
              <Button
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    const result = await api.dbDisconnect({ accountId });
                    if (result.warning)
                      setMessage(errorText({ code: result.warning }));
                  })
                }
              >
                연결 해제
              </Button>
            </>
          )}
        </div>
      </form>
      {busy && <p role="status">Supabase 연결을 확인하는 중…</p>}
      <ErrorLine message={message} />
      <details
        open={schema}
        onToggle={(event) => setSchema(event.currentTarget.open)}
      >
        <summary>스키마 준비 안내</summary>
        <div className="stack prepared-sql">
          <p>
            프로젝트 관리자가 Data API를 활성화하고 SQL Editor에서 아래 SQL을 한
            번 실행하세요. 사용할 이메일 계정은 Supabase Auth에 추가합니다.
          </p>
          <textarea
            aria-label="Supabase 스키마 SQL"
            readOnly
            value={migration}
            rows={8}
          />
          <Button
            onClick={() => {
              if (navigator.clipboard)
                void navigator.clipboard
                  .writeText(migration)
                  .then(() => setMessage("SQL을 복사했습니다."))
                  .catch(() => setMessage("SQL 입력란을 선택하여 복사하세요."));
              else setMessage("SQL 입력란을 선택하여 복사하세요.");
            }}
          >
            SQL 복사
          </Button>
        </div>
      </details>
    </section>
  );
}

function GitSettingsPanel({
  api,
  account,
  refresh,
  sectionRef,
}: {
  api: IntegrationsApi;
  account: SettingsAccount;
  refresh: () => Promise<void>;
  sectionRef: (el: HTMLElement | null) => void;
}) {
  const [auth, setAuth] = useState<GitSettings["auth"]>(
    account.git?.auth ?? "https",
  );
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [tools, setTools] = useState<GitTools | null>(null);
  const [check, setCheck] = useState<GitCheck | null>(null);
  const [createBranch, setCreateBranch] = useState(false);
  const accountId = account.id;
  function invalidate() {
    setCheck(null);
    setCreateBranch(false);
  }
  async function run(action: () => Promise<void>) {
    setBusy(true);
    setMessage("");
    try {
      await action();
    } catch (error) {
      setMessage(errorText(error));
    } finally {
      setBusy(false);
    }
  }
  function verify(form: HTMLFormElement, interactive: boolean) {
    if (!form.reportValidity()) return;
    const input = {
      accountId,
      auth,
      interactive,
      remote: value(form, "remote"),
      branch: value(form, "branch"),
      authorName: value(form, "authorName"),
      authorEmail: value(form, "authorEmail"),
    };
    invalidate();
    void run(async () => {
      const result = await api.gitCheck(input);
      setCheck(result);
      setTools(result.git);
    });
  }
  return (
    <section className="connection-section" ref={sectionRef} aria-busy={busy}>
      <div className="between wrap">
        <h3>Git</h3>
        <Badge tone={account.git ? "open" : "pending"}>
          {account.git ? "원격 읽기 확인" : "미설정"}
        </Badge>
      </div>
      {account.git?.checkedAt && (
        <p className="muted">최근 확인 {stamp(account.git.checkedAt)}</p>
      )}
      <div className="actions wrap">
        <Button
          disabled={busy}
          onClick={() =>
            void run(async () => setTools(await api.gitTools({ accountId })))
          }
        >
          Git 설치 확인
        </Button>
        {tools && (
          <span className="muted">
            Git {tools.version} · {tools.https ? "GCM 사용 가능" : "GCM 미설치"}{" "}
            · {tools.ssh ? "SSH 사용 가능" : "SSH 미설치"}
          </span>
        )}
      </div>
      <form
        key={account.git?.checkedAt ?? "default"}
        className="integration-form"
        onKeyDown={composing}
        onChange={invalidate}
        onSubmit={(event) => {
          event.preventDefault();
          verify(event.currentTarget, false);
        }}
      >
        <label className="field">
          인증 방식
          <select
            value={auth}
            onChange={(event) =>
              setAuth(event.target.value as GitSettings["auth"])
            }
          >
            <option value="https">HTTPS · Git Credential Manager</option>
            <option value="ssh">SSH · 시스템 에이전트</option>
          </select>
        </label>
        <label className="field">
          GitHub 저장소
          <input
            name="remote"
            placeholder={
              auth === "https"
                ? "https://github.com/OWNER/REPO.git"
                : "git@github.com:OWNER/REPO.git"
            }
            defaultValue={account.git?.remote}
            required
          />
        </label>
        <label className="field">
          브랜치
          <input
            name="branch"
            defaultValue={account.git?.branch ?? "main"}
            required
          />
        </label>
        <label className="field">
          커밋 작성자
          <input
            name="authorName"
            defaultValue={account.git?.authorName}
            required
          />
        </label>
        <label className="field">
          작성자 이메일
          <input
            type="email"
            name="authorEmail"
            defaultValue={account.git?.authorEmail}
            required
          />
        </label>
        <small>
          작성자 이름과 이메일은 커밋을 읽을 수 있는 사람에게 공개됩니다.
        </small>
        {auth === "ssh" && (
          <small>
            이미 실행 중인 SSH 에이전트와 검증된 GitHub 호스트 키를 사용합니다.
          </small>
        )}
        <div className="actions wrap">
          {auth === "https" && (
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={(event) => {
                const form = event.currentTarget.form;
                if (form) verify(form, true);
              }}
            >
              GitHub 로그인
            </button>
          )}
          <button className="btn" disabled={busy}>
            {auth === "ssh" ? "에이전트 및 원격 확인" : "원격 연결 확인"}
          </button>
        </div>
      </form>
      {busy && <p role="status">Git 연결을 확인하는 중…</p>}
      {check && (
        <div className="note stack">
          <strong>작성자 설정됨 · 인증 도구 준비됨 · 원격 읽기 확인</strong>
          <span>
            {check.remote} · {check.branch}
          </span>
          <small>게시 권한 미확인</small>
          {check.empty && (
            <label className="option">
              <input
                type="checkbox"
                checked={createBranch}
                onChange={(event) => setCreateBranch(event.target.checked)}
              />
              첫 브랜치 만들기
            </label>
          )}
          <button
            className="btn primary"
            disabled={busy || (check.empty && !createBranch)}
            onClick={() =>
              void run(async () => {
                await api.gitSave({
                  accountId,
                  checkId: check.checkId,
                  allowEmpty: createBranch,
                });
                invalidate();
                await refresh();
              })
            }
          >
            검사한 설정 저장
          </button>
        </div>
      )}
      {account.git && (
        <Button
          disabled={busy}
          onClick={() =>
            void run(async () => {
              await api.gitDisconnect({ accountId });
              invalidate();
              await refresh();
              setMessage(
                "앱의 Git 설정을 해제했습니다. Git 인증 계정은 시스템 인증 도구에서 관리합니다.",
              );
            })
          }
        >
          Git 연결 해제
        </Button>
      )}
      <ErrorLine message={message} />
    </section>
  );
}

export function DbSync({
  api,
  owner,
  organization,
  job,
  close,
  settings,
  started,
}: {
  api: IntegrationsApi;
  owner: Owner;
  organization: string;
  job?: Job;
  close: () => void;
  settings: () => void;
  started: (id: string) => void;
}) {
  const retry = job?.result?.kind === "db_sync" ? job.result : undefined;
  const [kind, setKind] = useState<DbPlan["scope"]>(
    retry?.scope ?? (owner.snapshotId ? "period" : "pending"),
  );
  const [plan, setPlan] = useState<DbPlan | null>(null);
  const [busy, setBusy] = useState(false);
  const [starting, setStarting] = useState(false);
  const [message, setMessage] = useState("");
  const [configure, setConfigure] = useState(false);
  const key = useRef("");
  const current = useRef(true);
  useEffect(() => {
    current.current = true;
    return () => {
      current.current = false;
    };
  }, []);
  async function prepare() {
    setBusy(true);
    setMessage("");
    setConfigure(false);
    try {
      const retryJobId = job?.id;
      const next = await api.dbPlan(
        kind === "period"
          ? { ...owner, kind, retryJobId }
          : { accountId: owner.accountId, kind, retryJobId },
      );
      if (current.current) {
        key.current = requestKey();
        setPlan(next);
      }
    } catch (error) {
      if (current.current) {
        setMessage(errorText(error));
        setConfigure(
          [
            "DB_NOT_CONNECTED",
            "DB_AUTH_REQUIRED",
            "DB_SCHEMA_MISMATCH",
          ].includes(errorCode(error)),
        );
      }
    } finally {
      if (current.current) setBusy(false);
    }
  }
  function dismiss() {
    if (starting) return;
    if (busy)
      void api.cancelReview({ accountId: owner.accountId }).catch(() => {});
    close();
  }
  async function start() {
    if (!plan || starting) return;
    setMessage("");
    setStarting(true);
    try {
      const result = await api.dbStart({
        accountId: owner.accountId,
        planId: plan.planId,
        idempotencyKey: key.current,
      });
      started(result.jobId);
    } catch (error) {
      setMessage(errorText(error));
    } finally {
      if (current.current) setStarting(false);
    }
  }
  return (
    <Modal title={plan ? "DB 반영 전 검토" : "DB 동기화"} close={dismiss}>
      <div className="stack">
        {!plan ? (
          <>
            <fieldset disabled={busy || !!retry} className="stack">
              <legend>동기화 범위</legend>
              <label className="option">
                <input
                  type="radio"
                  checked={kind === "period"}
                  disabled={!owner.snapshotId}
                  onChange={() => setKind("period")}
                />
                기간 내 청구 반영
              </label>
              <label className="option">
                <input
                  type="radio"
                  checked={kind === "pending"}
                  onChange={() => setKind("pending")}
                />
                미통지 건 갱신
              </label>
            </fieldset>
            <p className="muted">
              {kind === "period"
                ? "완료된 조회 기간 전체를 검토합니다. 검색과 선택은 반영 범위에 영향을 주지 않습니다."
                : "이 조직과 Supabase 사용자의 미통지 청구를 찾아 포털에서 상세를 다시 확인합니다."}
            </p>
            <button
              className="btn primary"
              disabled={busy || (kind === "period" && !owner.snapshotId)}
              onClick={() => void prepare()}
            >
              {busy ? "청구 상세를 확인하는 중…" : "반영 전 검토"}
            </button>
          </>
        ) : (
          <>
            <dl className="tally note review-tally">
              <div>
                <dt>조직</dt>
                <dd>{organization}</dd>
              </div>
              <div>
                <dt>대상</dt>
                <dd>
                  {plan.host} / {plan.table}
                </dd>
              </div>
              <div>
                <dt>DB 사용자</dt>
                <dd>{plan.email || plan.ownerId}</dd>
              </div>
              <div>
                <dt>범위</dt>
                <dd>
                  {plan.scope === "period"
                    ? plan.from + " ~ " + plan.to
                    : "미통지 청구"}
                </dd>
              </div>
              <div>
                <dt>반영 / 제외</dt>
                <dd>
                  {plan.count}건 / {plan.excluded.length}건
                </dd>
              </div>
            </dl>
            <p>
              <strong>청구 본문과 처리 결과를 전송합니다.</strong> 키가 같은
              청구는 갱신됩니다.
            </p>
            <details>
              <summary>전송 열 보기</summary>
              <p className="selectable">{plan.columns.join(", ")}</p>
            </details>
            {!!plan.excluded.length && (
              <details>
                <summary>제외 사유 보기</summary>
                <ul className="exclusions">
                  {plan.excluded.map((item, index) => (
                    <li key={index}>
                      {item.agency} · {item.registrationNumber}{" "}
                      <span>{item.reason}</span>
                    </li>
                  ))}
                </ul>
              </details>
            )}
            <button
              className="btn primary"
              disabled={!plan.count || starting}
              onClick={() => void start()}
            >
              {plan.count}건 반영
            </button>
          </>
        )}
        {busy && (
          <p role="status">대상 청구와 전송할 내용을 확인하고 있습니다.</p>
        )}
        {starting && <p role="status">반영 작업을 시작하고 있습니다.</p>}
        <ErrorLine message={message} />
        {configure && <Button onClick={settings}>Supabase 설정</Button>}
        <Button onClick={dismiss} disabled={starting}>
          {busy ? "검토 중지" : "닫기"}
        </Button>
      </div>
    </Modal>
  );
}

export function GitPublish({
  api,
  job,
  close,
  settings,
  started,
}: {
  api: IntegrationsApi;
  job: Job;
  close: () => void;
  settings: () => void;
  started: (id: string) => void;
}) {
  const [checkedFiles, setChecked] = useState<string[]>([]);
  const [plan, setPlan] = useState<GitPlan | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [starting, setStarting] = useState(false);
  const [message, setMessage] = useState("");
  const [configure, setConfigure] = useState(false);
  const key = useRef("");
  const current = useRef(true);
  const files =
    job.items?.filter((file) => file.state === "saved" && file.fileId) ?? [];
  const accountId = job.accountId;
  useEffect(() => {
    current.current = true;
    return () => {
      current.current = false;
    };
  }, []);
  async function prepare() {
    setBusy(true);
    setMessage("");
    try {
      const result = await api.gitPlan({
        accountId,
        jobId: job.id,
        fileIds: checkedFiles,
      });
      if (current.current) {
        key.current = requestKey();
        setPlan(result);
      }
    } catch (error) {
      if (current.current) {
        setMessage(errorText(error));
        setConfigure(errorCode(error) === "GIT_NOT_CONNECTED");
      }
    } finally {
      if (current.current) setBusy(false);
    }
  }
  async function start() {
    if (!plan || !confirmed || starting) return;
    setStarting(true);
    setMessage("");
    try {
      const result = await api.gitStart({
        accountId,
        planId: plan.planId,
        idempotencyKey: key.current,
        confirmed: true,
      });
      started(result.jobId);
    } catch (error) {
      setMessage(errorText(error));
    } finally {
      if (current.current) setStarting(false);
    }
  }
  function dismiss() {
    if (starting) return;
    if (busy) void api.cancelReview({ accountId }).catch(() => {});
    close();
  }
  return (
    <Modal
      title={plan ? "Git 게시 전 검토" : "Git 게시할 파일 선택"}
      close={dismiss}
    >
      <div className="stack">
        {plan ? (
          <>
            <dl className="note tally review-tally">
              <div>
                <dt>대상 저장소</dt>
                <dd>{plan.remote}</dd>
              </div>
              <div>
                <dt>브랜치</dt>
                <dd>{plan.branch}</dd>
              </div>
              <div>
                <dt>기준 커밋</dt>
                <dd>{plan.baseOid ?? "빈 저장소"}</dd>
              </div>
              <div>
                <dt>작성자</dt>
                <dd>
                  {plan.authorName} ({plan.authorEmail})
                </dd>
              </div>
              <div>
                <dt>전송량</dt>
                <dd>{bytes(plan.bytes)}</dd>
              </div>
            </dl>
            <ul className="exclusions review-files">
              {plan.changes.map((item) => (
                <li key={item.fileId}>
                  {item.path}{" "}
                  <span>
                    {
                      { add: "추가", same: "이미 동일함", conflict: "충돌" }[
                        item.state
                      ]
                    }
                  </span>
                </li>
              ))}
            </ul>
            <label className="option">
              <input
                type="checkbox"
                checked={confirmed}
                onChange={(event) => setConfirmed(event.target.checked)}
              />
              공개 범위 미확인. 첨부 내용과 파일명, 작성자 이메일이 이 저장소에
              공유되는 것을 확인했습니다.
            </label>
            <button
              className="btn primary"
              disabled={
                !confirmed ||
                starting ||
                !plan.changes.some((item) => item.state === "add") ||
                plan.changes.some((item) => item.state === "conflict")
              }
              onClick={() => void start()}
            >
              커밋하고 게시
            </button>
          </>
        ) : (
          <>
            <fieldset disabled={busy} className="stack selectable-files">
              <legend>저장에 성공한 파일</legend>
              {files.map((file) => (
                <label className="option" key={file.fileId}>
                  <input
                    type="checkbox"
                    checked={checkedFiles.includes(file.fileId!)}
                    onChange={(event) => {
                      const id = file.fileId!;
                      setChecked(
                        event.target.checked
                          ? [...checkedFiles, id]
                          : checkedFiles.filter((key) => key !== id),
                      );
                    }}
                  />
                  <span>{file.name}</span>
                </label>
              ))}
            </fieldset>
            <button
              className="btn primary"
              disabled={busy || !checkedFiles.length}
              onClick={() => void prepare()}
            >
              게시 전 검토
            </button>
          </>
        )}
        {busy && <p role="status">원격 브랜치와 선택한 파일을 확인하는 중…</p>}
        <ErrorLine message={message} />
        {configure && <Button onClick={settings}>Git 설정</Button>}
        <Button onClick={dismiss} disabled={starting}>
          {busy ? "검토 중지" : "닫기"}
        </Button>
      </div>
    </Modal>
  );
}
