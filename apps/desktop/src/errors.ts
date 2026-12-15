const messages: Record<string, string> = {
  INVALID_INPUT: "입력값과 조회 기간을 확인해 주세요.",
  SNAPSHOT_EXPIRED: "조회 결과가 만료되었습니다. 다시 조회해 주세요.",
  REF_OUT_OF_SCOPE: "현재 조직에서 이 작업을 다시 열어 주세요.",
  JOB_RUNNING: "진행 중인 작업이 끝난 뒤 다시 시도해 주세요.",
  JOB_BUSY: "진행 중인 작업이 끝난 뒤 다시 시도해 주세요.",
  PLAN_CHANGED: "검토 이후 대상이나 설정이 바뀌었습니다. 다시 검토해 주세요.",
  NO_FILES: "새로 처리할 파일이 없습니다.",
  CONTRACT_MISMATCH: "화면과 백엔드의 앱 버전이 일치하지 않습니다.",
  CAPTCHA_INVALID:
    "보안문자가 일치하지 않습니다. 새 이미지의 여섯 글자를 입력해 주세요.",
  CHALLENGE_EXPIRED: "보안문자가 만료되었습니다. 새 이미지를 받아 주세요.",
  AUTH_INVALID: "정보공개포털 아이디와 비밀번호를 확인해 주세요.",
  AUTH_EXPIRED: "정보공개포털에 다시 로그인해 주세요.",
  AUTH_LOCKED: "포털에서 계정이 잠겼습니다. 잠금 해제 후 다시 로그인해 주세요.",
  PORTAL_ACCOUNT_UNAVAILABLE: "포털에서 이용할 수 없는 계정입니다.",
  PORTAL_ACTION_REQUIRED:
    "정보공개포털 사이트에서 계정 확인을 마친 뒤 다시 로그인해 주세요.",
  PORTAL_PASSWORD_CHANGE_REQUIRED:
    "정보공개포털에서 비밀번호를 변경한 뒤 다시 로그인해 주세요.",
  PORTAL_CONSENT_REQUIRED:
    "정보공개포털에서 개인정보 이용에 다시 동의한 뒤 로그인해 주세요.",
  PORTAL_ADDRESS_UPDATE_REQUIRED:
    "정보공개포털에서 회원 정보의 주소를 갱신한 뒤 다시 로그인해 주세요.",
  PORTAL_SESSION_REDIRECT:
    "포털이 로그인 직후 다른 화면으로 이동시켰습니다. 공식 사이트에서 로그인 직후 화면을 확인해 주세요.",
  PORTAL_ID_MISMATCH:
    "이 조직에 연결했던 포털 아이디를 사용하세요. 다른 아이디는 계정을 추가해 연결할 수 있습니다.",
  PORTAL_FORBIDDEN: "정보공개포털에서 접근을 허용하지 않았습니다.",
  PORTAL_FORMAT_CHANGED: "포털 응답 형식을 확인할 수 없습니다.",
  PORTAL_PAGE_INCOMPLETE:
    "조회 결과의 일부를 확인하지 못했습니다. 기간을 줄여 다시 조회해 주세요.",
  RATE_LIMITED: "서버가 요청을 제한했습니다. 잠시 뒤 직접 다시 시도해 주세요.",
  NETWORK_TIMEOUT: "서버 응답 시간이 초과되었습니다.",
  NETWORK_ERROR: "서버에 연결할 수 없습니다.",
  UPSTREAM_5XX: "연결한 서버에서 오류가 발생했습니다.",
  CANCELLED: "작업을 중지했습니다.",
  VAULT_UNAVAILABLE:
    "이 기기의 보안 저장소에 접근할 수 없습니다. 로그인 정보를 저장하지 않고 시도하거나 저장소를 확인해 주세요.",
  PATH_DENIED:
    "폴더에 접근할 수 없거나 경로가 변경되었습니다. 폴더를 다시 선택해 주세요.",
  DISK_FULL: "저장 공간이 부족합니다.",
  NAME_COLLISION: "대상 위치에 같은 이름의 파일이 있습니다.",
  ATTACHMENT_LENGTH: "서버가 알린 크기와 받은 파일 크기가 다릅니다.",
  ATTACHMENT_INVALID: "서버가 정상 첨부 파일을 반환하지 않았습니다.",
  FILE_CHANGED: "저장 후 파일이 변경되었거나 이동했습니다.",
  DB_NOT_CONNECTED: "Supabase 프로젝트를 연결해 주세요.",
  DB_AUTH_REQUIRED: "Supabase 사용자로 다시 로그인해 주세요.",
  DB_SCHEMA_MISMATCH:
    "Supabase에서 OGK 테이블과 필수 열을 확인할 수 없습니다. 스키마 준비 안내를 확인해 주세요.",
  DB_FORBIDDEN: "현재 Supabase 사용자에게 필요한 테이블 권한이 없습니다.",
  DB_PAGE_INCOMPLETE: "미통지 청구 전체를 확인할 수 없습니다.",
  DB_LOGOUT_UNCONFIRMED:
    "이 기기의 연결을 해제했습니다. Supabase의 원격 세션 종료는 확인할 수 없습니다.",
  DB_RESPONSE_INVALID: "Supabase의 응답을 확인할 수 없습니다.",
  REMOTE_OUTCOME_UNKNOWN:
    "원격 반영 결과를 확인하지 못했습니다. 작업 기록에서 확인해 주세요.",
  GIT_AUTH_FAILED: "Git 인증을 확인해 주세요.",
  GIT_NOT_FOUND: "지원되는 위치에 시스템 Git을 설치한 뒤 다시 검사해 주세요.",
  GIT_GCM_MISSING: "HTTPS 게시에는 Git Credential Manager가 필요합니다.",
  GIT_GCM_UNSUPPORTED:
    "GitHub 로그인을 지원하는 Git Credential Manager가 필요합니다.",
  GIT_LOGIN_CANCELLED: "GitHub 로그인 또는 인증 확인이 완료되지 않았습니다.",
  GIT_NOT_CONNECTED: "Git 저장소와 브랜치를 설정해 주세요.",
  GIT_AUTHOR_INVALID: "작성자 이름과 이메일 주소를 확인해 주세요.",
  GIT_REMOTE_INVALID:
    "인증 방식에 맞는 GitHub.com 저장소 주소를 입력해 주세요.",
  GIT_BRANCH_INVALID: "브랜치 이름을 확인해 주세요.",
  GIT_BRANCH_MISSING: "원격 저장소에 이 브랜치가 없습니다.",
  GIT_EMPTY_CONFIRM_REQUIRED: "빈 저장소에 첫 브랜치를 만들지 확인해 주세요.",
  GIT_REMOTE_READ_FAILED:
    "원격 읽기에 실패했습니다. 저장소 주소와 GitHub 인증을 확인해 주세요.",
  GIT_PUSH_FAILED: "원격에 게시되지 않았습니다. 게시 권한을 확인해 주세요.",
  GIT_DIVERGED: "게시 대상 브랜치가 바뀌었습니다. 다시 검토해 주세요.",
  GIT_PATH_CONFLICT: "원격의 기존 파일이나 폴더와 게시 경로가 충돌합니다.",
  GIT_TIMEOUT: "Git 작업의 대기 시간이 초과되었습니다.",
  GIT_WORKSPACE_INVALID:
    "앱의 Git 작업 공간을 확인할 수 없습니다. Git 설정을 다시 연결해 주세요.",
  SSH_NOT_FOUND: "OpenSSH 설치를 확인해 주세요.",
  SSH_HOST_UNVERIFIED: "known_hosts에 검증된 GitHub 호스트 키가 필요합니다.",
  SSH_AUTH_FAILED: "SSH 에이전트와 GitHub에 등록한 공개 키를 확인해 주세요.",
};

export function errorCode(error: unknown) {
  return typeof error === "object" &&
    error &&
    "code" in error &&
    typeof error.code === "string"
    ? error.code
    : "";
}

export function errorText(error: unknown) {
  const code = errorCode(error);
  if (
    code === "RATE_LIMITED" &&
    error &&
    typeof error === "object" &&
    "retryAt" in error &&
    typeof error.retryAt === "string"
  ) {
    const when = new Date(error.retryAt);
    if (Number.isFinite(when.valueOf()))
      return (
        "서버가 요청을 제한했습니다. " +
        when.toLocaleString("ko-KR") +
        " 이후에 다시 시도해 주세요."
      );
  }
  return messages[code] ?? "작업을 완료하지 못했습니다. 다시 시도해 주세요.";
}

export const requestKey = () =>
  globalThis.crypto.getRandomValues(new Uint32Array(4)).join("-");
