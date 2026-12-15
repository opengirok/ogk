# OGK Desktop 구현 착수 가이드

[전체 설계](desktop-design.md)와 [확정 시안](mockups/ogk-desktop.html)을 기준으로 구현한다. 시작점은 같은 웹 UI를 브라우저의 fixture 모드와 설치형 Tauri 창에서 실행하는 작은 흐름이다. 첫 흐름은 가상 계정의 청구 내역 → `복수청구` 행 → 청구별 결과 → 파일 저장 검토 → 작업 기록으로 닫는다. 화면과 OS 연결을 검증한 뒤 각 단계를 실제 OGK Rust 작업에 연결한다.

## 검증한 개발 기준

| 구성 | 확인된 버전과 결과 |
|---|---|
| macOS 개발기 | Apple Silicon, macOS 27.2.1, Xcode 27.2. 격리된 Rust 1.100.1, OpenSSL 3.5.10 경로를 사용했다. 기존 `cargo check --locked --offline --all-targets`, `cargo build --locked --offline`, `cargo test --locked --offline --no-run`이 통과했다. `ogk --help`, `ogk fetch bills --help`로 CLI 진입점과 옵션을 확인했다. |
| 웹 프런트엔드 | Node.js 26.15.0, npm 11.21.3, React·React DOM 19.3.1, Vite 8.4.3, `@vitejs/plugin-react` 6.3.1, TypeScript 7.0.2. 격리 실험에서 타입 검사와 웹 번들 빌드가 통과했다. 제품 빌드의 시작 버전으로 사용하고 루트 설정과 npm 잠금 파일에 고정한다. [Node.js 릴리스](https://nodejs.org/en/about/previous-releases), [React 버전](https://react.dev/versions), [Vite 가이드](https://vite.dev/guide/) |
| Tauri 호스트 | Rust `tauri` 2.13.1, `tauri-build` 2.8.1, `tauri-plugin-dialog` 2.9.0, npm `@tauri-apps/api` 2.13.0, `@tauri-apps/cli` 2.13.1. Apple Silicon에서 별도의 최소 앱을 빌드해 숨겨진 로컬 WebView에서 등록 명령 호출·Channel 수신·허용하지 않은 명령 거부를 확인했다. 명령 권한 설정과 폴더 선택 플러그인은 컴파일했으며, 실제 폴더 선택·보안 저장소는 제품 인수에서 확인한다. [Tauri 2.13](https://v2.tauri.app/blog/tauri-2.13/), [Tauri capabilities](https://v2.tauri.app/security/capabilities/) |
| Windows 검증기 | Windows 11 x64, `x86_64-pc-windows-msvc`, Microsoft C++ Build Tools, WebView2 Evergreen, macOS에서 정한 Node·Rust 기준이 필요하다. Win11 x64의 WebView2, MSVC 빌드, 설치, 폴더 선택, IME, Narrator 확인을 첫 Windows 작업으로 잡는다. [Tauri 개발 선행 조건](https://v2.tauri.app/start/prerequisites/) |

검증은 현재 CLI와 임시 Tauri 실험 앱을 대상으로 했다. 프로젝트 안에는 착수 문서와 계약 fixture를 남긴다. Apple Silicon macOS 14 장치, Windows 11 장치, 실제 포털 세션과 서명된 설치 파일은 아래 단계의 인수 대상이다.

### 현재 저장소에서 CLI 빌드 재현

프로젝트에서 기존 잠금 파일로 `cargo check --locked --all-targets` 및 `cargo build --locked`를 실행한다. 검사와 빌드 단계는 기존 Git·Supabase 테스트에 연결하지 않는다. 도움말 확인은 실행 파일을 대상으로 한다.

macOS에서 `openssl-sys 0.9.72` 오류가 발생하면 설치한 OpenSSL 개발 헤더와 라이브러리 경로를 확인한다. 이 점검에서는 Homebrew OpenSSL 병을 임시 디렉터리에 풀고 `OPENSSL_DIR`과 `OPENSSL_STATIC=1`을 해당 명령에만 설정해 기존 잠금 파일 그대로 빌드했다. 일반적인 Homebrew 설치에서는 아래처럼 확인한다. [기존 Cargo 잠금 파일](../Cargo.lock), [git2의 SSH·OpenSSL 의존성](https://docs.rs/crate/git2/0.18.3)

```sh
OPENSSL_DIR="$(brew --prefix openssl@3)" OPENSSL_STATIC=1 cargo check --locked --all-targets
OPENSSL_DIR="$(brew --prefix openssl@3)" OPENSSL_STATIC=1 cargo build --locked
./target/debug/ogk --help
./target/debug/ogk fetch bills --help
```

Rust CLI 빌드에서 기존 미사용 의존성과 코드에 대한 경고가 남는다. 실제 Git·Supabase·Slack 명령이 실행될 수 있는 현재 테스트는 범위를 확인한 뒤 모의 응답이나 테스트 계정으로 실행한다. [현재 CLI 테스트와 의존성 분석](cli-audit.md)

## 첫 구현 변경의 디렉터리와 실행 진입점

```text
Cargo.toml                       루트 패키지와 워크스페이스, CLI 기본 타깃
src/main.rs                      기존 CLI 진입점
src/lib.rs                       데스크톱에서 사용할 공용 Rust API
apps/desktop/
  package.json                   dev, typecheck, build, test, tauri 스크립트
  src/
    api/                         OgkApi 및 Tauri·fixture 어댑터
    screens/                     목록, 상세, 파일 저장, 작업 기록, 계정, 설정
  src-tauri/
    Cargo.toml                   ogk_core 경로 의존성과 Tauri 호스트
    build.rs                     명령을 등록하는 AppManifest
    tauri.conf.json              개발 URL, 로컬 자산, 윈도우와 CSP
    capabilities/main.json       main WebView의 명령 허용 목록
    src/                         명령 어댑터, AppState, OS 저장소·폴더 연동
docs/fixtures/desktop-ipc-v1.json  첫 구현에서 공유할 계약 예제
```

- Vite 개발 주소는 `127.0.0.1:1420`, `strictPort`로 고정한다. `frontendDist`는 `../dist`, 개발용 주소와 CSP는 개발 설정에 둔다. Vite의 최소 브라우저 타깃은 `safari17`과 `edge111`을 시작값으로 두고 실제 지원 하한의 WKWebView와 WebView2에서 번들을 실행해 조정한다. [Tauri의 Vite 설정](https://v2.tauri.app/start/frontend/vite/)
- 기존 루트 `Cargo.lock`을 워크스페이스 잠금 파일로 갱신한다. `apps/desktop/package-lock.json`과 Rust·Node 버전 선언을 첫 변경에 추가한다. `ogk`, `ogk_core`, `ogk-desktop`의 CLI·라이브러리·앱 타깃을 명확히 두며, 데스크톱 전용 빌드의 기능과 의존성은 의존성 트리와 양 OS 빌드로 확인한다.
- 다음 실행 명령은 위 앱 진입점을 만든 뒤 사용할 기본 개발 흐름이다. 화면 개발과 테스트는 브라우저 fixture 어댑터를, 앱 실행은 Tauri 어댑터를 연결한다. 설치 파일을 만드는 릴리스 빌드는 브라우저 fixture 진입점을 포함하지 않는다.

```sh
cd apps/desktop
npm ci
npm run typecheck
npm test
npm run dev
```

```sh
cd apps/desktop
npm run tauri -- dev
npm run tauri -- build
```

## 구현 순서와 완료 기준

| 순서 | 작업 | 완료 기준 |
|---|---|---|
| 1. 웹 화면과 IPC 첫 흐름 | 시안 레이아웃을 React로 옮기고 독립 `OgkApi`를 정의한다. 가짜 계정과 포털 fixture로 `app_bootstrap`, `jobs_subscribe`, `bills_query_start`, `bills_list`, `bills_group`부터 연결한다. | 브라우저와 Apple Silicon Tauri에서 같은 화면 결과를 확인한다. 시안의 동일 제목 소속 건이 `복수청구` 한 행으로 보이고 상세에서 전체 결과를 비교할 수 있다. Windows의 최소 빌드와 호출 검증은 동일한 계약으로 병행한다. |
| 2. CLI에서 코어 추출 | `src/client.rs`의 인증, 목록, 상세, 첨부를 공용 API로 연결한다. 앱 진입점에서는 `panic`·무시한 결과를 오류 반환으로 교체한다. 포털 테스트용 fixture를 비식별화하고 페이지 반복·포털 포맷 변화·로그인 만료를 재현한다. | `cargo test --locked --lib`의 fixture 테스트와 기존 CLI 도움말 회귀가 통과한다. 페이지를 가로지르는 중복 제목과 계정별 결과 분리가 앱 계약과 일치한다. |
| 3. 계정과 저장 | Rust에 계정 보관·이전, `folders_pick`, 저장 계획과 첨부 스트리밍, SQLite 작업 이력을 추가한다. 민감 입력·계정 전환·작업 취소를 연결한다. | 정확한 범위로 파일을 받고 동일 파일을 건너뛴다. 중단 후 작업 이력과 저장된 파일을 복구한다. 계정·폴더 참조·명령 권한 검증, Windows와 macOS 시스템 폴더·보안 저장소 검증이 통과한다. |
| 4. 패키지 베타 | Windows NSIS와 macOS DMG를 각 OS에서 생성·서명하고 앱 데이터 마이그레이션과 업데이트 경로를 검증한다. | 개발 도구 없는 기기에서 설치 후 로그인·조회·복수청구·파일 저장·복구가 완료된다. Narrator, VoiceOver, 한글 IME, 좁은 창과 포커스 복귀를 확인한다. |
| 5. 외부 연동 | Git 게시, Supabase 동기화, Slack 알림을 개별 기능으로 구현한다. | 로컬 저장 흐름의 동작과 분리해 각 연동의 계정 범위, 실패, 재시도 및 재개를 격리된 테스트 대상에서 확인한다. |

프런트엔드 테스트는 브라우저 fixture로 화면과 동작을 반복 검증하고, Rust 테스트는 임시 데이터베이스·임시 폴더와 모의 포털을 사용한다. Windows의 설치형 앱 자동 시험은 `tauri-driver`와 WebView2 WebDriver를 우선 검증한다. macOS의 실제 WKWebView는 기본 `tauri-driver` 자동화 범위 밖이므로 로컬 IPC 자동 점검과 WKWebView에서의 설치·VoiceOver 인수 시험을 수행한다. [Tauri WebDriver 지원](https://v2.tauri.app/develop/tests/webdriver/), [Tauri API 모의 테스트](https://v2.tauri.app/develop/tests/mocking/)

## 실제 포털 및 배포 검증 순서

- **포털 읽기**에서 승인된 테스트 계정과 비식별 응답으로 `totalPage`, 페이지 상한·마지막 페이지, 여러 부서에서의 처리번호 안정성, 날짜와 통지 상태, `scui`를 확인한다. 이전 페이지와 응답이 반복되면 미완료 조회로 끝내며 완료된 스냅샷을 유지한다.
- **저장 검증**에서 `atchFileList`, `dntcFileList`의 의미와 중복을 확인한다. 디스크 부족과 권한 변경, 같은 이름 충돌, 파일 확정 직전·직후 앱 종료, 임시 파일과 DB 기록의 불일치를 테스트한다. 사용자가 승인한 경로와 검토한 청구·첨부 식별자만 작업 대상으로 사용한다.
- **릴리스 전** Windows와 macOS의 깨끗한 테스트 기기, 코드 서명 자격, 운영 포털 테스트 계정을 확보한다. 서명 비밀은 릴리스 환경의 비밀 저장소에 두며, Apple 공증과 Windows 설치 파일 신뢰 검증 결과를 릴리스에 기록한다. 공개에 앞서 정상 설치·제거·업그레이드 및 이전 DB로 되돌리기 절차를 확인한다. [Tauri 배포](https://v2.tauri.app/distribute/)
