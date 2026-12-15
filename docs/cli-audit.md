# OGK Rust CLI 코드 분석

분석 기준은 `7287eb0`의 `ogk` 2.2.1이다. 추적 중인 Rust 소스 19개, `Cargo.toml`, `Cargo.lock`, 기존 사용법과 Supabase 문서를 검토했다. 이 문서의 동작 설명은 코드에서 확인한 결과다. 앱 구현에서 바꿀 동작은 [데스크톱 앱 설계](desktop-design.md)에 제안한다.

## 진입점과 명령

Cargo는 Rust 2021 단일 실행 파일 `ogk`를 빌드한다. `main`은 Tokio 런타임에서 현재 디렉터리 계열의 `.env` 로드를 시도한 뒤 Clap으로 인수를 파싱하고 명령을 분기한다. 운영 모듈은 TOML과 인수를 사용하며 `.env` 값을 직접 읽는 호출은 없다. 명령 디스패처와 `main`이 반환 오류를 버리므로 Clap 파싱 오류, 패닉, 반환된 애플리케이션 오류는 종료 동작이 서로 다르다. 여러 실패 경로가 종료 코드 0까지 도달한다. [Cargo.toml](../Cargo.toml#L1), [main.rs](../src/main.rs#L13), [commands/mod.rs](../src/commands/mod.rs#L24)

| 명령과 옵션 | 실제 동작과 기본값 |
|---|---|
| `auth login --org ORG [-u/--username USER] [-p/--password PASSWORD]` | 저장된 조직에는 둘 중 하나라도 생략하면 기존 로그인 정보를 재사용한다. 신규 조직에는 둘 다 필요하며, 누락 시 안내를 출력하고 반환한다. 제공된 두 값으로 포털 인증 후 계정 레코드를 저장한다. 첫 계정은 조직 키와 `default` 키에 각각 저장된다. 기존 키로 재등록하면 해당 키의 파일·Slack 설정도 새 레코드로 교체되며, `default` 사본과 값이 달라질 수 있다. [commands/auth.rs](../src/commands/auth.rs#L51), [utils/auth.rs](../src/utils/auth.rs#L73) |
| `auth list` | 계정 TOML 전체를 `Debug`로 출력하며 가역 인코딩된 비밀번호와 조직별 웹훅도 포함한다. 파일 부재나 파싱 실패 시 `unwrap`으로 종료할 수 있다. [commands/auth.rs](../src/commands/auth.rs#L44) |
| `auth files --org ORG [-l/--local PATH] [-r/--remote URL]` | 조직별 필드를 수정하고 `default` 레코드가 해당 조직을 가리키면 같은 값으로 수정한다. 미등록 조직은 값을 적용하지 않고 저장을 시도한다. 두 옵션을 동시에 주면 두 번 읽고 저장한다. [commands/auth.rs](../src/commands/auth.rs#L132), [utils/auth.rs](../src/utils/auth.rs#L104) |
| `auth integration --org ORG [--slack-webhook-url URL]` | 조직에 웹훅을 기록한다. Clap에서는 옵션이지만 실행 시 누락하면 `unwrap`에서 종료한다. 다운로드·동기화 알림은 전역 웹훅을 읽으므로 이 값은 현재 발송에 쓰이지 않는다. [commands/auth.rs](../src/commands/auth.rs#L155), [utils/log.rs](../src/utils/log.rs#L10) |
| `config list` | 전역 파일 설정, Supabase 호스트·키, Slack 웹훅을 표시한다. 비밀 값도 그대로 출력한다. [commands/config.rs](../src/commands/config.rs#L31), [utils/config.rs](../src/utils/config.rs#L23) |
| `config files [--local-repository PATH] [--remote-repository URL]` | 전역 값을 갱신한다. 표시되는 기본 로컬 경로는 `~/.ogk/.data`다. 실제 다운로드 경로와 Git URL은 조직별 필드를 쓰며, 전역 원격값은 첨부 처리의 활성화 조건에만 관여한다. [commands/config.rs](../src/commands/config.rs#L59), [utils/config.rs](../src/utils/config.rs#L58), [files.rs](../src/files.rs#L28), [files.rs](../src/files.rs#L101) |
| `config sync [--supabase-host HOST] [--supabase-api-key KEY]` | 전역 연결 값을 저장한다. 설정 명령에서 접속이나 스키마 검사를 수행하지 않는다. [commands/config.rs](../src/commands/config.rs#L37), [database/supabase.rs](../src/database/supabase.rs#L16) |
| `config integration [--slack-webhook-url URL]` | 알림에서 실제 사용하는 전역 웹훅을 저장한다. [commands/config.rs](../src/commands/config.rs#L81), [utils/log.rs](../src/utils/log.rs#L10) |
| `fetch bills [--org ORG] [--from DATE] [--to DATE] [--page N] [--page-size N]` | 계정 기본값은 `default`, 날짜 양끝은 각각 KST 오늘, 페이지는 1, 크기는 10이다. 포털 목록 `Bills` 전체를 들여쓴 JSON으로 stdout에 출력한다. 날짜 범위나 양수 페이지를 앱 수준에서 별도로 검증할 필요가 있다. [commands/fetch.rs](../src/commands/fetch.rs#L7), [client.rs](../src/client.rs#L195) |
| `download [--org ORG] [--from DATE] [--to DATE] [--with-slack-notification BOOL]` | `default`, KST 오늘, Slack 끔이 기본이다. 날짜 범위 청구를 조회하고 Git 원격 내용을 가져온 뒤 첨부파일을 저장한다. 새 파일이 있다고 집계되면 커밋 및 push를 시도한다. [commands/download.rs](../src/commands/download.rs#L11) |
| `sync [--org ORG] [--from DATE] [--to DATE] [--with-slack-notification BOOL]` | 기본 계정은 `default`, Slack은 끔이다. 날짜 양끝이 비어 있으면 DB에 이미 있는 미통지 건을 갱신한다. 한쪽이라도 지정하면 기간 동기화이며, 시작일만 빠지면 KST 어제, 종료일만 빠지면 KST 오늘을 사용한다. [commands/sync.rs](../src/commands/sync.rs#L14), [commands/sync.rs](../src/commands/sync.rs#L115) |

## 포털 인증과 조회

1. `Client::new`는 요청 헤더와 쿠키 저장소를 구성한다. `GET /com/login/memberLogin.do` HTML의 `var result = ...` 스크립트에서 CSRF JSON을 추출한다. `POST /com/login/memberLogin.ajax`에 사용자명, 비밀번호, `agent=PC`, CSRF 두 필드를 폼으로 전송한다. 계정별로 별도의 클라이언트와 쿠키가 필요하다. 지금은 명령 실행마다 다시 로그인한다. [client.rs](../src/client.rs#L210), [client.rs](../src/client.rs#L269), [client.rs](../src/client.rs#L327)
2. `error_msg`가 `로그인 완료`이면 `mainView.do`를 요청해 `scui`를 찾는다. 정규식의 값 그룹 대신 일치한 전체 선언을 저장한다. 180일 경과 메시지면 `hash=true`와 당시 `scui`로 `mainView.do`를 다시 POST하고 후속 응답 검증 없이 성공을 반환한다. 그 외 로그인 오류와 JSON 해석 오류는 계정 오류 메시지와 패닉으로 이어진다. HTTP 상태, 세션 만료, 포털 응답 형식 변경, 자격 증명 거절을 각각 분류해야 한다. `scui` 양식과 비밀번호 변경 흐름은 모의 응답과 승인된 테스트 계정으로 검증할 대상이다. [client.rs](../src/client.rs#L284)
3. 목록은 `POST /rqestMlrd/rqestDtls/reqstDocSrchList.ajax`에 `stRceptDt`·`edRceptDt`, `viewPage`, `selRowPage`·`rowPage`, `scui`를 폼으로 보낸다. 고정값은 `totalPage=0`, `sort=rqestDtList`, `searchYn=Y`, `moveStatus=L`, `chkDate=nonClass`다. 응답은 `list: Vec<DtlVo>`와 `vo.totalPage`다. 코드 주석은 `totalPage`를 전체 건수로 해석한다. `DtlVo`의 다수 필드가 필수 문자열이므로 단일 필드 누락도 전체 역직렬화 실패로 이어질 수 있다. 포털이 실제로 허용하는 페이지 크기와 전체 건수 의미는 확인이 필요하다. [client.rs](../src/client.rs#L68), [client.rs](../src/client.rs#L459)
4. 상세 조회는 처리등록번호, 상태코드, `deptSn`, `scui` 등을 폼에 넣는다. 상태 `141`, `143`, `1411`, `1413`, `1415`, `1421`, `163`, `165`, `1861`에는 `reqstDocDecsnNotie.do`, 그 외에는 `reqstDocDetail.do`를 먼저 요청한다. 첫 응답의 스크립트는 발견했지만 `BillWithFiles`로 해석하지 못했을 때만 반대 경로를 한 번 호출한다. 스크립트가 없거나 대체 응답도 해석하지 못하면 `BillReturnType::None`이 되므로 첨부 없음, 접근 불가, 포털 변경을 현재 결과만으로 구별하기 어렵다. 선언된 `RedirectedBillWithFiles`는 이 흐름에서 사용하지 않는다. [client.rs](../src/client.rs#L163), [client.rs](../src/client.rs#L371)
5. 상세 응답에는 본문 `dtlVo`와 선택적인 `atchFileList`, `dntcFileList`가 있다. 실제 저장 루프는 `atchFileList`만 사용하며 `POST /util/FileDownload.do`에 `fileUploadNo`와 `fileSn`을 보내 응답 전체를 `Bytes`로 읽는다. 다운로드의 HTTP 상태 및 본문이 포털 오류 페이지인지 확인하는 처리가 없다. [client.rs](../src/client.rs#L151), [client.rs](../src/client.rs#L356), [files.rs](../src/files.rs#L101)

## 다운로드, Git, Slack

- `download`는 페이지 크기 1로 전체 건수를 읽고, 두 번째 요청의 페이지 크기로 건수 전체를 넣은 다음 상세를 순차 조회한다. 목록 서버 상한이 있거나 총건수와 응답 길이가 어긋나면 일부 청구를 놓칠 수 있다. 진행 표시도 상세 완료 전에 증가한다. 첨부 저장 결과를 버리고 다운로드 목록에는 추가하므로 로컬 쓰기에 실패해도 성공으로 집계할 수 있다. [commands/download.rs](../src/commands/download.rs#L61), [files.rs](../src/files.rs#L108)
- Git 처리는 `git2`를 사용한다. `FileManager::new`는 조직별 로컬 경로와 원격 주소, 기본 Git 설정 `user.name`·`user.email`을 요구한다. 경로 부재 시 clone을 시도하며 clone 함수는 그 경로에 `remove_dir_all`을 호출한다. SSH 콜백은 기본적으로 `~/.ssh/id_ed25519`를 지정하고 패스프레이즈와 agent 처리를 제공하지 않는다. 앱의 사용자 선택 경로에는 이 초기화 동작을 그대로 연결할 수 없다. [files.rs](../src/files.rs#L28), [files.rs](../src/files.rs#L213)
- `origin/main`을 fetch하고 이미 최신인 경우를 제외하면 `refs/heads/main`을 갱신하고 강제 checkout한다. fast-forward 가능한 상태인지 검사하지 않으며 fetch·checkout 결과도 일부 버린다. 업로드는 인덱스의 `*`를 대상으로 커밋하고 `refs/heads/main`, `refs/remotes/origin/main` push를 시도한다. push 오류는 stderr에만 남기고 성공 `Oid`를 반환한다. 재실행 후 모든 첨부가 기존 파일로 분류되면 신규 다운로드가 0건이므로 남은 커밋의 게시를 다시 시도하지 않는다. 앱에서는 로컬 저장과 외부 게시 결과를 각각 추적해야 한다. [files.rs](../src/files.rs#L229), [files.rs](../src/files.rs#L257), [commands/download.rs](../src/commands/download.rs#L124)
- 폴더명은 `접수일자_청구제목`, 파일명은 `처리등록번호_처리기관명_원본파일명` 형태의 조합이다. 일부 문자만 치환하고 경로 문자열을 이어 붙인다. 루트 이탈, 심볼릭 링크와 Windows reparse point, 예약 이름, 길이, 유니코드 정규화·대소문자 충돌을 처리해야 한다. 현재 중복 판정은 경로 존재 여부이고 쓰기는 대상에 직접 수행된다. 따라서 중단된 파일, 이름이 겹치는 서로 다른 첨부, 저장된 파일의 무결성 검증이 필요하다. [client.rs](../src/client.rs#L181), [files.rs](../src/files.rs#L142)
- Slack은 선택한 단계의 콘솔 문구를 전역 웹훅으로 `{text: message}` POST한다. 다운로드에는 중간 단계와 파일명이 포함된 완료 메시지, 기간 동기화에는 진행·완료 메시지, 미통지 갱신에는 마지막 저장 안내가 해당한다. Slack의 HTTP 실패나 전송 실패를 작업 결과에 반영하지 않는다. [utils/log.rs](../src/utils/log.rs#L10), [utils/slack.rs](../src/utils/slack.rs#L4), [commands/download.rs](../src/commands/download.rs#L144), [commands/sync.rs](../src/commands/sync.rs#L99)

## Supabase 동기화

| 흐름 | 실제 동작 | 구현 전 해결할 점 |
|---|---|---|
| 미통지 상태 갱신 | `GET /rest/v1/bills`에서 `141`, `143`, `151`, `1411`, `1415`를 제외하는 필터로 조회한다. 상세를 순차 조회하고 해석된 `dtlVo`만 모아 upsert를 시도한다. `dept_sn` 누락 시 `1`을 사용한다. | 필터에 닫는 괄호가 하나 더 있다. 읽기 쿼리에 사용자·조직 범위와 페이지 처리가 없고, 상세 실패를 조용히 버리므로 계정별 범위와 항목별 결과가 필요하다. 완료 상태 집합과 상세 경로 선택 집합은 용도가 다르며 실제 상태 정의를 확인해야 한다. [commands/sync.rs](../src/commands/sync.rs#L41) |
| 지정 기간 동기화 | 목록 요청 2회 후 상세를 30건 단위 `join_all`로 읽고, 성공한 상세 전체를 메모리에 모아 한 번에 upsert한다. | 포털 목록 누락, 과도한 동시성·배치 크기, 일부 실패에 대한 별도 집계가 필요하다. 상세 전송 실패는 패닉으로 진행을 끊을 수 있고, 두 번째 목록 실패와 일부 DB 오류는 성공 코드로 끝날 수 있다. [commands/sync.rs](../src/commands/sync.rs#L136) |
| 대상 스키마 | 읽는 리소스는 `bills`, 쓰는 리소스는 `information_disclosure_request`다. 기존 문서는 `bills`만 만들며 모든 열을 `varchar(11)`로 정의하고 `proc_org_full_name`이 없다. | 운영에서 두 이름이 테이블·뷰로 연계되는지 확인하고 동일한 계약으로 조회와 upsert를 검증한다. `group_id`의 SHA-1 hex만 해도 40자리다. 계정 범위가 포함된 키와 기존 데이터 마이그레이션을 명시적으로 결정해야 한다. [database/mod.rs](../src/database/mod.rs#L30), [database/models.rs](../src/database/models.rs#L68), [supabase.md](supabase.md#L10) |
| 응답과 자격 증명 | 단일 전역 API 키를 `Authorization: Bearer`와 `apikey`에 넣는다. POST는 `Prefer: resolution=merge-duplicates`를 사용한다. HTTP 200/201을 받아도 본문을 항상 `Vec<BillRow>`로 역직렬화한다. | PostgREST는 기본 쓰기 응답 본문이 없으므로 기록이 이미 반영된 후에도 파싱 오류가 날 수 있다. 응답 형태와 재시도 계약을 함께 확정한다. 기존 문서가 요구하는 `service_role`·secret 키는 앱에서 보관하거나 사용하지 않는다. [database/supabase.rs](../src/database/supabase.rs#L16), [database/mod.rs](../src/database/mod.rs#L39), [PostgREST 응답 규약](https://docs.postgrest.org/en/v14/references/api/preferences.html), [Supabase API 키](https://supabase.com/docs/guides/api/api-keys) |

`BillRow`의 32개 필드는 처리번호·접수번호·청구일·청구 제목과 내용·결과·상태·기관과 담당자·결재 정보·사용자 ID 등을 매핑한다. `group_id`는 `제목_본문`의 SHA-1이다. 공개일은 `othbcOprtnDt`가 우선이고 비어 있으면 `othbcPrearngeDt`이며, 결과 설명은 결정 내용 우선, 비어 있으면 비공개 사유다. 여러 선택형 값이 `Some("")`로 저장될 수 있다. 집계용 `group_id`와 동기화 고유 키는 의미가 다르다. [공유 데이터 스키마](../src/schema.rs), [포털 필드 매핑](../src/database/models.rs#L8)

## 저장 형식과 문서 차이

- `~/.ogk/credentials`는 `accounts` 맵을 담는 TOML이다. 조직명·사용자명·Base64 비밀번호·파일 경로·Slack 웹훅이 들어간다. `~/.ogk/config`는 전역 파일 설정, Supabase 호스트 및 평문 키, 전역 Slack 웹훅을 담는 TOML이다. 두 파일 모두 `File::create`로 덮어쓰며 원자적 교체·잠금·권한 설정이 없다. `load_or_new`는 읽기 오류를 설정 없음으로 처리하고, 읽기에 성공한 파일의 파싱 오류는 전달한다. 앱은 기존 파일을 읽기 전용으로 가져오고 `default` 사본의 불일치를 처리해야 한다. [utils/auth.rs](../src/utils/auth.rs#L12), [utils/auth.rs](../src/utils/auth.rs#L174), [utils/config.rs](../src/utils/config.rs#L9), [utils/config.rs](../src/utils/config.rs#L78)
- README의 `auth files --local-repository`·`--remote-repository`는 실제 `auth` 플래그인 `--local`·`--remote`와 다르다. 긴 `*-repository` 플래그는 `config files`에서 사용한다. README의 원격 값 예시 `owner/repo`는 CLI가 SSH URL 등으로 정규화하지 않고 저장한다. `~/.ogk/.data`는 전역 기본값이며 실제 다운로드에 필요한 조직별 경로로 자동 적용되지 않는다. 조회 예시의 종료 날짜도 시작 날짜보다 앞선다. [readme.md](../readme.md#L19), [readme.md](../readme.md#L57), [commands/auth.rs](../src/commands/auth.rs#L24), [commands/config.rs](../src/commands/config.rs#L10), [files.rs](../src/files.rs#L28)
- `Cargo.toml`은 `githb.com` 메타데이터와 `README.md` 파일명을 선언하며 저장소에는 `readme.md`가 있다. 대소문자를 구분하는 파일시스템에서 Cargo 패키징을 확인할 항목이다. 잠금 파일에는 `reqwest` 0.12.4, `git2` 0.18.3, `libgit2-sys`, `libssh2-sys`, `native-tls`, `openssl-sys`가 있으므로 OS별 링크 및 TLS·인증서 검증이 필요하다. 추적 파일 목록에 `.env.swp`가 있으며 내용은 확인하지 않았다. [Cargo.toml](../Cargo.toml#L8), [Cargo.lock](../Cargo.lock), [git2 0.18.3 문서](https://docs.rs/crate/git2/0.18.3)

## 전체 소스 파일 지도

| 파일 | 역할 |
|---|---|
| [main.rs](../src/main.rs) | 환경 초기화, Clap 진입점, Tokio 런타임 |
| [commands/mod.rs](../src/commands/mod.rs) | 하위 명령 선언과 실행 분기 |
| [commands/auth.rs](../src/commands/auth.rs) | 포털 인증 시험, 계정과 조직 설정 CLI |
| [commands/config.rs](../src/commands/config.rs) | 전역 파일·DB·Slack 설정 CLI |
| [commands/fetch.rs](../src/commands/fetch.rs) | KST 기본값이 있는 페이지 조회와 JSON 출력 |
| [commands/download.rs](../src/commands/download.rs) | 기간 다운로드, Git 갱신·게시, 진행 출력 |
| [commands/sync.rs](../src/commands/sync.rs) | 미통지 갱신과 기간별 포털→DB 파이프라인 |
| [client.rs](../src/client.rs) | 포털 DTO, 쿠키·CSRF·`scui`, 목록·상세·첨부 요청 |
| [files.rs](../src/files.rs) | 파일명, 중복 확인, 파일 쓰기, `git2` 및 SSH |
| [database/mod.rs](../src/database/mod.rs) | DB 추상화, 조회 및 upsert 지원 |
| [database/models.rs](../src/database/models.rs) | 상세→DB 행 매핑과 SHA-1 그룹 ID |
| [database/supabase.rs](../src/database/supabase.rs) | PostgREST 어댑터와 외부 연결 테스트 |
| [utils/mod.rs](../src/utils/mod.rs) | 유틸리티 모듈 선언 |
| [utils/auth.rs](../src/utils/auth.rs) | 조직별 자격 증명·기본 계정과 TOML |
| [utils/config.rs](../src/utils/config.rs) | 전역 TOML, 기본 경로, 설정 출력 |
| [utils/date.rs](../src/utils/date.rs) | 고정 UTC+09:00 KST 형식 |
| [utils/log.rs](../src/utils/log.rs) | 콘솔과 선택적 Slack 발송 연결 |
| [utils/progress.rs](../src/utils/progress.rs) | 사람이 읽는 진행 로그의 이모지 상수 |
| [utils/slack.rs](../src/utils/slack.rs) | 웹훅 클라이언트와 빈 URL 호출 테스트 |

코드 동작은 소스에서 분석했다. 구현 착수 준비에서 Apple Silicon용 임시 Rust·OpenSSL 환경을 구성한 뒤 현재 잠금 파일의 컴파일 검사, CLI 빌드와 도움말 실행을 확인했다. 기존 Git 및 Supabase 테스트는 기본 계정과 외부 상태에 의존하며, Slack 테스트는 빈 URL에서 결과를 검증하지 않는다. 포털·Git·Supabase·Slack의 실제 연결 검증은 별도 테스트 환경에서 수행한다. [빌드 확인 결과](implementation-readiness.md), [files.rs](../src/files.rs#L318), [database/supabase.rs](../src/database/supabase.rs#L83), [utils/slack.rs](../src/utils/slack.rs#L19)
