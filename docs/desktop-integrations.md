# OGK Desktop 실계정 연동 구현 명세

이 문서는 [데스크톱 설계](desktop-design.md)의 첫 실계정 버전을 정의한다. [Tauri 호스트](../apps/desktop/src-tauri/src/main.rs)가 예시 모드와 별도로 실제 청구 조회, 첨부 저장, Supabase 반영과 Git 게시를 제공하는 방식과 완료 기준을 다룬다. 실행과 연결 절차는 [데스크톱 설정과 사용](desktop-setup.md)을 참고한다.

## 1. 사용자가 시작하는 곳

| 진입점 | 화면과 완료 조건 |
|---|---|
| 첫 실행 → `예시 데이터` → `내 계정 연결` | 현재 예시를 즉시 둘러볼 수 있다. 설치 앱의 조직 선택기 아래와 왼쪽 `계정 및 연동`에 연결 버튼을 둔다. 브라우저에서는 `설치 앱에서 연결할 수 있습니다`만 표시하고 실제 입력란을 만들지 않는다. |
| `계정 및 연동 → 정보공개포털` | 조직 별칭, open.go.kr 아이디, 비밀번호, 직접 입력하는 6자리 보안문자, 기본 해제된 `이 기기에 로그인 정보 저장` → `로그인 확인 후 추가`. 성공하면 실계정으로 전환하고 오늘 포함 최근 7일(KST)을 한 번 조회한다. 조회 실패와 로그인 실패를 구분한다. 동일 화면에서 계정 추가, 별칭 변경, 기본 계정 지정, 재인증, 로그아웃, 연결 해제를 제공한다. |
| 조직 선택기 → 별칭 또는 `예시로 돌아가기` | 항상 `예시 데이터` 또는 `실제 데이터 · 조직명`을 표시한다. 마지막 모드와 기본 실계정을 기억한다. 실계정 0개는 정상 상태로 `계정 연결`과 `예시 보기`를 제공한다. 다시 열 때 저장된 자격은 `저장한 정보로 로그인`을 누르고 새 보안문자를 직접 입력해 사용한다. 인증 없이도 설정과 해당 기기의 작업 기록을 볼 수 있다. |
| `청구 내역 → 조회` | 실계정에서는 날짜 편집과 조회 실행을 구분한다. 날짜 변경만으로 포털을 호출하지 않는다. 새로고침은 마지막 확정 기간을 조회한다. 조회 중 중지, 실패 시 이전 완료 목록과 그 기간 유지, 성공 시에만 교체한다. |
| `파일 저장 → 폴더 선택 → 저장 전 검토 → 저장` | `계정 및 연동 → 저장 폴더`에서도 변경한다. 폴더를 고르지 않았으면 첫 검토 때 선택기를 연다. 저장 후 `작업 기록`에서 성공·건너뜀·실패와 재시도를 확인한다. DB나 Git을 설정하지 않아도 끝까지 동작한다. |
| `계정 및 연동 → Supabase` → `청구 내역 → DB 동기화` | 프로젝트와 DB 사용자를 연결한다. `기간 내 청구 반영` 또는 `미통지 건 갱신`을 선택하고 대상과 전송 내용을 검토한 뒤 `N건 반영`을 누른다. 미연결 시 설정으로 안내하고 돌아오면 검토부터 시작한다. |
| `계정 및 연동 → Git` → `작업 기록 → 저장 결과 → Git 게시` | 저장소, 브랜치, 작성자, 인증 방법을 설정한다. 저장에 성공한 파일을 직접 체크하고 변경 목록을 검토한 뒤 `커밋하고 게시`한다. 게시 실패는 저장 성공을 바꾸지 않는다. |

설정은 현재 조직의 한 화면에 네 섹션으로 둔다. 각 섹션에 연결 상태, 최근 확인 시각, 실패 이유와 다음 동작을 표시한다. 미설정 연동이 다른 섹션을 막지 않는다. 좁은 창과 접힌 탐색에서도 아이콘의 접근 가능한 이름과 메뉴로 진입한다. 설정에서 돌아오면 기존 검색·정렬·스크롤·포커스를 복원한다. 대화상자는 Esc로 닫고 한글 조합 중 Enter 제출을 막는다. 진행은 텍스트와 `aria-live`로 알린다.

### 한 목록과 두 데이터 원천

- [현재 앱](../apps/desktop/src/App.tsx)의 `accounts[0]` 필수 검사, 고정 예시 배지, 고정 `folderRef: "preview"`, 10초 완료 대기와 첫 행 자동 상세 요청을 모드별로 분기한다. 실계정의 첫 행은 목록 데이터로만 미리 보여 준다. 상세 펼치기 또는 저장 검토 시에만 원격 상세를 읽는다.
- [기존 스냅샷](../src/preview/mod.rs)의 목록·그룹·토큰·선택 연산을 공유한다. 한 계정, 한 기간의 모든 페이지를 수집한 뒤 제목을 trim + NFC 처리한다. 같은 비어 있지 않은 제목 2건 이상은 `multi`, 나머지는 `single`이다. 빈 제목끼리는 묶지 않는다. `group_id`는 원본 값으로 유지한다. 검색 후 체크는 일치한 원본만, 그룹 상세와 `전체 첨부 저장`은 필터와 무관한 전체 원본을 가리킨다. 기존 개별·그룹 비교와 뒤로 가기 동작을 유지한다.
- 브라우저의 [fixture](../apps/desktop/src/api/fixture.ts)는 메모리만, Tauri 예시는 기존 `preview.sqlite3`만 사용한다. 설치 앱의 동일 실행 파일에서 모드를 바꾼다. 실계정은 별도 `ogk.sqlite3`와 실서비스 어댑터를 사용한다. 예시 모드에서 실제로 허용하는 진입은 명시적 계정 연결·전환뿐이다. 모의 저장 결과를 외부로 보낼 수 없다. 실서비스 실패 시 가상 결과를 섞지 않는다.

## 2. Rust 경계와 상태

[기존 DTO](../apps/desktop/src/api/types.ts)와 [Rust 모델](../src/preview/model.rs)을 유지한다. `ogk_core`의 desktop 기능에 포털과 DB용 비동기 HTTP 및 공용 변환을 추가한다. [CLI 변환](../src/database/models.rs)도 쓰는 [공용 매핑](../src/schema.rs) `PortalBill(DtlVo) → BillRow`를 공유하되 터미널 출력, CLI 설정 로더, Slack, 기존 `FileManager`를 불러오지 않는다. Tauri는 OS 저장소·폴더 선택기·Git 프로세스와 작업 수명을 맡는다. 현재 `Mutex<Preview>`를 네트워크 대기 동안 잡지 않는다. 필요한 입력을 복사하고 결과를 반영할 때 계정과 세대를 재검사한다. SQLite와 동기 I/O는 블로킹 작업으로 분리한다.

### IPC 추가분

기존 `contractVersion: 1`에 선택 필드와 명령을 추가한다. 브라우저는 `features` 부재 시 실연동을 숨긴다. [desktop.ts](../apps/desktop/src/api/desktop.ts)에만 실제 명령을 연결한다. 요청은 `{request: {...}}`와 camelCase를 사용한다. 아래의 `A`는 `accountId`, `K`는 `idempotencyKey`, `Owner`는 기존 `{accountId,snapshotId}`다.

| 명령 | 입력 → 반환 |
|---|---|
| `app_bootstrap` | 기존 필드 + `mode: fixture \| live`, `features: ["integrations"]`, `activeAccountId?`, `defaultAccountId?`. `accounts`는 현재 모드 목록이다. |
| `settings_get`, `account_activate` | 전자는 실계정 별칭 목록과 선택한 A의 로그인·저장 여부, 폴더 표시명, DB 호스트·연결 상태, Git 원격·브랜치·작성자·검사 결과를 반환한다. 후자는 `{mode,accountId?}`를 검증해 전환 후 bootstrap을 반환한다. |
| `portal_challenge` | `{accountId?,challengeId?,action:"new" \| "refresh" \| "audio" \| "cancel"}` → `{challengeId,mime,bytes}` 또는 취소 시 `null`. |
| `accounts_connect`, `accounts_reauth` | `{name,login,password,remember,challengeId,captcha,K}` 또는 `{A,useSaved,login?,password?,remember?,challengeId,captcha,K}` → `Account`. 저장값 사용과 새 입력은 배타적이다. |
| `accounts_update`, `accounts_logout`, `accounts_disconnect` | `{A,name?,makeDefault?}` 또는 `{A}` → 갱신된 설정. 해제는 영향 범위를 먼저 확인한다. |
| `folders_pick` | `{A}` → `{folderRef,displayPath}` 또는 취소 시 `null`. 발급된 참조만 기존 `PlanRequest`에 전달한다. |
| `db_connect`, `db_check`, `db_disconnect` | `{A,projectUrl,publishableKey,email,password,remember}` 또는 `{A}` → `{state,host,checkedAt?,schemaVersion?}`. 연결 확인은 읽기만 한다. |
| `db_plan_start`, `db_plan_get`, `db_start` | `{...Owner,kind:"period",K}` 또는 `{A,kind:"pending",K}` → `Accepted`. `{A,planId}` → `{planId,host,table,columns,count,excluded,asOf}`. `{A,planId,K}` → `Accepted`. |
| `git_check`, `git_save`, `git_disconnect` | 검사 입력은 `{A,remote,branch,authorName,authorEmail,auth:"https" \| "ssh",interactive}`. 결과는 Git 가용성, 인증 수단, 원격 읽기와 브랜치 상태, `checkId`다. `{A,checkId}`로 확인한 설정만 저장한다. 해제는 `{A}`다. |
| `git_plan`, `git_start` | `{A,jobId,fileIds[]}` → `{planId,remote,branch,baseOid,authorName,authorEmail,changes[],bytes}`. `{A,planId,K}` → `Accepted`. |

실제 타입에서는 약어를 풀어 쓴다. 기존 `bills_*`, `download_*`, `jobs_*` 이름은 유지한다. DB 검토는 기존 다운로드 계획처럼 완료 이벤트의 `result: {kind:"db_plan",planId}`를 받은 뒤 `db_plan_get`으로 읽는다. 진행과 중지는 기존 작업 채널과 `jobs_cancel`을 사용한다. [build.rs](../apps/desktop/src-tauri/build.rs)의 `COMMANDS`, `generate_handler!`, [main 권한](../apps/desktop/src-tauri/capabilities/main.json)의 개별 `allow-…`를 함께 갱신한다. 로컬 `main`만 허용하고 외부 탐색·새 창을 차단한다. 기존 IPC 전용 CSP와 `withGlobalTauri: false`를 유지한다. 셸, 임의 파일·URL·SQL, 자격 조회 명령을 노출하지 않는다. [Tauri 권한 범위](https://v2.tauri.app/security/capabilities/)

### 소유권과 작업

- Rust가 발급한 불변 UUID가 실계정 키다. 표시명 변경은 키에 영향을 주지 않는다. 모드·활성 계정·세대·설정 버전을 참조와 함께 검사한다. 전환하면 이전 조회를 취소하고 양쪽의 선택, 상세, 계획, 토큰, 대기 응답을 폐기한다. 잘못된 소유자는 `REF_OUT_OF_SCOPE`, 만료는 `SNAPSHOT_EXPIRED` 또는 `PLAN_CHANGED`다. 쓰기는 앱 전체 하나로 제한하며 완료·중지 전 계정 전환과 관련 설정 변경은 `JOB_RUNNING`로 막는다.
- `jobs_subscribe` 후 시작하고 반환 전 이벤트도 `jobId`로 보관한다. 기존 `Job`에 선택적 `kind`(생략 시 download), `failed`, DB 건수 또는 Git OID와 원격 확인 여부를 추가한다. 외부 작업은 파일 배열이 비어도 별도 요약을 표시한다. 이벤트마다 `accountId,jobId,seq`를 넣고 완료 결과에 `db_sync`, `git_publish`를 추가한다. 오류도 대기 Promise를 종료한다. 재접속·이벤트 누락 시 `jobs_get`으로 대조하고 마지막 순번 이후만 반영한다.
- `(accountId,종류,K)`와 요청 지문으로 같은 실행은 기존 job을 반환하고 다른 내용은 거절한다. 비밀번호는 지문에 넣지 않는다. 계획은 대상·설정·스냅샷·파일 검증값 또는 원격 기준점을 고정하며 10분 후 만료한다. 실행 직전 재검사한다. 취소는 새 항목을 중단하고 현재 파일·배치·push 결과를 대조한다. `succeeded/partial/failed/cancelled/interrupted/needsReview`를 구분한다.
- `ogk.sqlite3`는 트랜잭션과 `user_version`으로 새로 만든다. `accounts`(id, 별칭, 로그인 식별 지문, 기본 여부), `settings`(account_id, 버전, DB 프로젝트·소유자·보관함 참조, Git 설정), `destinations`(account_id, folder_ref, 실제 경로·폴더 식별값), `jobs`, `job_items`, `saved_files`(계정, 폴더, 첨부 지문, 상대경로, 길이, SHA-256)를 둔다. 모든 자식 조회와 외래 키에 계정 범위를 포함한다. 시작 시 남은 running을 interrupted로 전환하고 미확정 외부 쓰기는 needsReview로 복구한다. 청구 본문과 포털 원문은 SQLite에 캐시하지 않는다. 로컬 경로·파일명·Git 작성자 정보가 기기에 남음을 안내한다.

## 3. 로그인과 포털 읽기

### 자격 증명

설치 앱의 로컬 폼에서만 입력한다. 비밀번호와 키는 마스킹하고 비제어 입력의 값을 제출 시 한 번만 전용 명령으로 보낸다. 비밀번호를 trim하지 않는다. 제출 직후와 닫기·전환 시 DOM을 비운다. React 상태, URL, 브라우저 저장소, 클립보드 자동 복사, Rust Debug, 로그·분석, 채널, 오류에 비밀번호·키·세션·보안문자·원문 응답을 남기지 않는다. 원격 문자열은 텍스트로 렌더링한다. 비밀이 포함된 요청의 역직렬화 오류도 안전한 코드로 변환한다.

기본은 세션 한정이다. 저장에 동의한 경우에만 [macOS Keychain](https://developer.apple.com/documentation/security/keychain-services) 또는 [Windows Credential Manager](https://learn.microsoft.com/en-us/windows/win32/api/wincred/nf-wincred-credwritew)에 앱 식별자 + 계정 UUID + 서비스 + 버전으로 구분해 저장한다. 포털은 아이디·비밀번호, DB는 프로젝트와 사용자에 묶인 갱신 토큰과 연결 키를 보관한다. 저장된 DB 연결의 `db_check`는 보관함의 갱신 토큰으로 세션을 복원한다. DB 비밀번호는 저장하지 않는다. 새 항목 저장·확인 → SQLite 참조 교체 → 이전 항목 정리 순서로 처리한다. 실패 시 기존 연결을 보존하고 `VAULT_UNAVAILABLE`과 `이번만 사용`을 제공한다. [CLI 자격 파일](../src/utils/auth.rs)의 Base64 값, 전역 설정, 환경 파일을 읽거나 이관하지 않는다.

포털 로그인 식별자는 계정별 salt를 둔 지문으로 대조한다. 다른 아이디 재인증은 거절하고 새 계정 추가로 안내한다. 포털 로그아웃은 해당 포털 세션·저장 자격·메모리 자료를 지운다. 별도 연결인 DB와 Git은 각 섹션에서 해제한다. DB 연결 해제는 해당 세션만 종료하고 기기 토큰을 지운다. 네트워크 실패 시 원격 종료 미확인을 표시한다. [Supabase 로그아웃 범위](https://supabase.com/docs/reference/javascript/auth-signout) 계정 연결 해제는 별도 확인 후 두 서비스 자격과 해당 계정의 로컬 설정·기록을 삭제한다. 보관함 삭제 실패는 재시도할 참조를 유지한다. 다운로드, 원격 DB 행, Git 커밋과 공유 인증 도구의 계정은 지우지 않는다. 다시 추가하면 새 UUID가 생긴다고 해제 전에 안내한다.

### 사용자가 직접 푸는 보안문자

[정보공개포털 공개 로그인 폼](https://www.open.go.kr/com/login/memberLogin.do)의 아이디 로그인 스크립트와 [CLI 클라이언트](../src/client.rs)의 차이를 반영한다. 2026년 12월 15일 macOS 진단판에서 샘플 계정으로 확인한 결과, 180일 비밀번호 변경 안내 화면에도 로그인 세션이 유지됐다. 같은 세션에서 비밀번호를 변경하지 않고 청구 내역 화면을 열고 목록 조회를 완료했다.

1. 추가·재인증 화면을 열 때 Rust가 새 쿠키 저장소로 `GET /com/login/memberLogin.do`를 호출하고 CSRF를 추출한다. 같은 세션에서 `GET /captcha.do`로 보안문자를 받는다. 발급한 `challengeId`를 창·의도·기존 계정 또는 신규 시도에 묶는다. 쿠키와 CSRF는 Rust 메모리에만 둔다.
2. `보안문자 6자리` 입력 옆에 `새 이미지`와 `음성 듣기`를 둔다. 음성은 같은 세션의 `/captchaAudio.do`를 사용한다. 이미지·음성만 유형과 크기를 제한해 IPC로 전달하고 임시 blob URL은 교체·닫기 시 해제한다. 필요하면 CSP의 `img-src`, `media-src`에만 `blob:`을 허용한다. 새 이미지, 창 닫기, 계정 변경, 만료 시 이전 답과 참조를 무효화한다.
3. 사용자가 직접 여섯 문자를 입력하고 제출할 때 한 번만 `POST /com/login/memberLogin.ajax`에 `mberId,pwd,agent=PC,csrf,captcha`를 폼 전송한다. CSRF 추가 필드는 현재 폼 계약에 맞춘다. 저장한 로그인 정보도 같은 절차를 거친다. 중복 제출·보안문자 재사용·자동 풀이·자동 로그인 재시도를 금지한다.
4. `error_code=12`는 `CAPTCHA_INVALID`로 새 이미지를 보여 주고 입력에 포커스를 둔다. `55`는 잠금, `03`은 이용 불가다. `88`이 비밀번호 재설정을 요청하거나 임시 비밀번호를 사용하면 변경 안내를 표시한다. 정상 응답에서도 개인정보 재동의와 주소 수정 조건을 각각 확인한다. 필요한 조치는 공식 사이트에서 마친 뒤 앱에서 새 인증을 시작한다.
5. 정상 응답 또는 180일 비밀번호 변경 안내를 받으면 `POST /com/main/mainView.do`에서 `scui`를 확인한다. 같은 출처의 일반 메인 주소로 이동시키면 한 번만 따라간다.
6. 180일 안내 문구가 확인되면 `88` 응답이어도 로그인을 계속한다. 메인에서 비밀번호 변경 화면으로 이동시키면 같은 세션으로 안내 화면을 열고, 정보공개청구내역 메뉴가 있는지 확인한다. 이어서 `GET /rqestMlrd/rqestDtls/reqstDocList.do`가 허용되고 유효한 `scui`가 있으면 계정을 연결한다. 두 화면에 로그인 정보를 다시 전송하거나 비밀번호 변경 양식을 제출하지 않는다. 로그인 화면으로 돌아가거나 세션 값이 비어 있으면 재인증을 안내한다. 비밀번호 변경이나 재동의를 다시 요구하면 해당 단계에서 멈춘다.

### 조회와 제한

- Rust는 `https://www.open.go.kr`의 고정 경로만 사용한다. 인증서 검증을 유지하고 리디렉션은 자동 추적하지 않는다. 앱 전체 포털 요청은 동시에 1개, 시작 간격 최소 1초로 둔다. 이는 앱의 보수적 기본값이다. 연결 10초, 일반 응답 30초, 파일은 무수신 30초로 제한한다. 429 또는 명시적 차단은 대기열을 멈추고 `RATE_LIMITED`와 재시도 가능 시각을 표시한다. [Retry-After](https://www.rfc-editor.org/rfc/rfc9110.html#section-10.2.3)의 초 또는 HTTP 날짜를 우선하고 부재 시 60초 후 수동 재시도한다. 이 대기는 로그인과 보안문자 요청에도 적용한다. 승인·로그인 없이 자동 반복하는 경로는 두지 않는다.
- `/rqestMlrd/rqestDtls/reqstDocSrchList.ajax`는 CLI의 날짜·정렬 폼, `viewPage=1`부터 `selRowPage=rowPage=10`과 현재 `scui`를 사용한다. KST 양끝 포함 날짜를 검증한다. `vo.totalPage`를 한 번에 받을 크기로 쓰지 않는다. 빈 페이지까지 순회하고 총량 힌트와 대조한다. 페이지 반복, 식별자 충돌, 건수·페이지 수 어느 쪽으로도 설명되지 않는 누락, 상한 100페이지 도달 후 추가 결과는 `PORTAL_PAGE_INCOMPLETE`로 기간 축소를 안내한다.
- 원본 키는 계정 + `rqestProcRegstrNo` + `deptSn`, 표시 번호는 `rqestRceptNo`다. 누락된 키에 임의 부서 번호를 붙이지 않는다. 불명확한 행은 확인 필요로 표시하고 저장·반영에서 제외한다. 상세는 CLI의 처리 상태별 `reqstDocDecsnNotie.do` 또는 `reqstDocDetail.do`를 사용하고 응답의 소유자와 원본 키를 검증한다. 확인된 정상 대체 서식만 한 번 전환한다. 접근 거절, 로그인 복귀, 알 수 없는 HTML은 다른 경로로 재요청하지 않는다.
- `atchFileList`의 유효한 항목을 저장 대상으로 한다. `dntcFileList`만 있거나 필드 의미를 확정할 수 없으면 `첨부 유형 확인 필요`로 제외한다. 미조회, 빈 배열, 미통지, 접근 제한, 해석 실패를 구분한다. 포털의 파일 식별 필드는 Rust가 보관하고 화면에는 임의의 첨부 참조만 보낸다.

오류는 기존 `{code}`에 필요 시 `phase,retryAt,diagnosticId`를 더한다. 인증 거절은 `AUTH_INVALID`, 권한 거절은 `PORTAL_FORBIDDEN`, 형식 변화는 `PORTAL_FORMAT_CHANGED`, 연결·응답 지연은 `NETWORK_TIMEOUT`, 서버 장애는 `UPSTREAM_5XX`로 분리한다. 원문 대신 한국어 안내와 `다시 로그인`, `기간 줄이기`, `다시 시도` 등 가능한 동작만 보인다.

## 4. Supabase 연결과 동기화

### 한 번 준비할 것과 앱에서 할 일

프로젝트 관리자가 Data API를 활성화하고 아래 SQL을 한 번 적용하며, 사용할 이메일 로그인이 준비돼 있어야 한다. 앱의 `스키마 준비 안내`에서 SQL을 읽고 복사할 수 있게 한다. 앱에서 관리자 권한을 요청하거나 DDL을 실행하지 않는다. 사용자는 설치 앱에서 프로젝트 URL, publishable key, **Supabase 사용자** 이메일·비밀번호를 입력하고 `로그인 및 연결 확인`을 누른다. 포털 자격과는 독립적이다.

1. 첫 버전은 `https://<project-ref>.supabase.co`의 단일 프로젝트 호스트만 허용한다. 사용자 정보·포트·추가 경로·쿼리·프래그먼트·리디렉션을 거절한다. `sb_publishable_` 형식만 받고 `sb_secret_`, legacy JWT(anon·service_role), DB 연결 문자열은 전송 전에 거절한다. [Supabase 키 종류와 헤더](https://supabase.com/docs/guides/getting-started/api-keys)
2. Rust가 `apikey`에 publishable key를 넣고 `POST /auth/v1/token?grant_type=password`에 이메일·비밀번호를 JSON으로 보낸다. 이후 Data API에는 같은 `apikey`와 `Authorization: Bearer <사용자 access_token>`을 사용한다. `GET /auth/v1/user`에서 확인한 사용자 UUID를 소유자로 고정한다. 세션 만료 시 계정별 잠금 아래 `grant_type=refresh_token`으로 한 번 갱신하고 교체된 토큰을 반영한다. 사용자 불일치·갱신 거절은 `DB_AUTH_REQUIRED`로 멈춘다. [Auth 엔드포인트](https://github.com/supabase/auth/blob/master/README.md)와 [세션 수명](https://supabase.com/docs/guides/auth/sessions)
3. `GET /rest/v1/ogk_bills_v1?select=<아래 열 전체>&owner_id=eq.<uid>&account_id=eq.<A>&limit=1`로 조회 계약을 점검한다. `200 []`는 빈 조회 성공이다. RLS 격리나 쓰기까지 검증했다고 표시하지 않는다. 테이블·열·충돌 키 부재는 `DB_SCHEMA_MISMATCH`로 준비 안내를 열고, 403·42501은 `DB_FORBIDDEN`으로 권한 확인을 안내한다. 유효한 새 연결을 확인한 뒤에만 기존 설정을 교체한다.

### 비파괴 설치 SQL

[예전 안내](supabase.md)는 `bills`의 단일 처리번호 PK와 `varchar(11)`, 관리자 키를 전제한다. [실제 CLI](../src/database/mod.rs)는 `bills`를 읽고 `information_disclosure_request`에 쓴다. 두 객체의 관계와 소유권을 가정할 수 없으며 [BillRow](../src/schema.rs)의 긴 본문과 `proc_org_full_name`도 고려해야 한다. 데스크톱은 읽기와 쓰기 모두 새 테이블 하나로 고정한다. 기존 객체와 정책을 변경하거나 자동 복사·이중 쓰기·실패 시 대체 조회를 하지 않는다. 이미 같은 이름이 있으면 트랜잭션을 중단하고 정의와 정책을 대조한다.

```sql
begin;
create table public.ogk_bills_v1 (
  owner_id uuid not null references auth.users(id),
  account_id uuid not null,
  registration_proc_number text not null check (btrim(registration_proc_number) <> ''),
  dept_sn text not null check (btrim(dept_sn) <> ''),
  registration_number text not null,
  request_date date not null,
  request_subject text not null,
  request_description text not null,
  proc_org_name text,
  proc_org_full_name text,
  proc_org_dept_name text,
  open_status text,
  open_status_code text,
  notice_date date,
  result_description text,
  notice_state text not null check (notice_state in ('pending','notified','unknown')),
  primary key (owner_id, account_id, registration_proc_number, dept_sn)
);
create index ogk_bills_v1_pending on public.ogk_bills_v1
  (owner_id, account_id, notice_state, registration_proc_number, dept_sn);
alter table public.ogk_bills_v1 enable row level security;
revoke all on public.ogk_bills_v1 from public, anon, authenticated;
grant select, insert, update on public.ogk_bills_v1 to authenticated;
create policy ogk_read on public.ogk_bills_v1 for select to authenticated
  using ((select auth.uid()) = owner_id);
create policy ogk_add on public.ogk_bills_v1 for insert to authenticated
  with check ((select auth.uid()) = owner_id);
create policy ogk_change on public.ogk_bills_v1 for update to authenticated
  using ((select auth.uid()) = owner_id)
  with check ((select auth.uid()) = owner_id);
commit;
```

[테이블 권한](https://supabase.com/docs/guides/api/securing-your-api)과 [RLS 정책](https://supabase.com/docs/guides/database/postgres/row-level-security)을 함께 적용한다. DB의 보안 경계는 Supabase 사용자다. 한 사용자가 소유한 여러 포털 계정은 복합 키와 Rust의 모든 조회·쓰기에서 `account_id`로 분리한다. 같은 DB 사용자로 직접 API를 호출하면 그 소유자의 다른 계정도 읽을 수 있다. 서로 접근하면 안 되는 조직은 별도 Auth 사용자를 사용한다. 포털 아이디나 별칭에 DB 권한을 부여하지 않는다.

기존 자료는 관리자가 백업 후 실제 객체·뷰·정책·소유자를 확인한 다음, 검증된 소유자와 계정 UUID를 대응시킬 수 있는 행만 별도 이관한다. 이를 위해 설정에 `계정 식별자 보기`를 둔다. 부서 누락·중복·잘린 값은 수동 대조하며 앱에서는 기간을 다시 조회해 채울 수도 있다. 롤백은 앱에서 새 연결을 해제하고 기존 CLI와 테이블을 유지하는 방식이다.

### 검토 및 실행

- `기간 내 청구 반영`은 현재 완료된 조회의 **기간 전체**를 대상으로 한다. 검색·체크와 무관하다고 표시한다. `미통지 건 갱신`은 소유자·계정 + `notice_state=eq.pending`으로 처리번호·부서 순 정렬해 100건씩 빈 페이지까지 먼저 읽는다. 쓰기 전에 대상 키를 고정하고 해당 계정의 포털 상세를 다시 읽는다. 통지일이 유효하면 notified, 없고 접수·처리 중이면 pending, 그 외 unknown이다. CLI의 상태 제외 문자열을 복사하지 않는다.
- 두 경로 모두 상세 검증이 끝난 원본만 사용한다. 메모리에서 위 열만 허용 목록으로 변환한다. 날짜는 ISO 형식, 빈 통지일은 null이다. 담당자·전화번호·포털 아이디·첨부·세션은 전송하지 않는다. 검토에는 조직, 호스트, DB 사용자 식별 표시, 테이블, 기간 또는 갱신 범위, **청구 본문과 결과 포함**, 전송 열·건수·제외 이유, 같은 키는 갱신된다는 점을 표시한다. 0건이면 실행할 수 없다.
- 승인 후 최대 50행씩 `POST /rest/v1/ogk_bills_v1?on_conflict=owner_id,account_id,registration_proc_number,dept_sn&select=owner_id,account_id,registration_proc_number,dept_sn`, `Prefer: resolution=merge-duplicates,return=representation`을 사용한다. [PostgREST upsert](https://docs.postgrest.org/en/stable/references/api/tables_views.html#upsert)와 [반환 형식](https://docs.postgrest.org/en/stable/references/api/preferences.html)을 따른다. 2xx와 반환 키 집합·건수가 모두 맞아야 확정한다. 빈 본문·응답 유실 시 해당 소유자·계정·키로 재조회해 보낸 열과 대조한다. 확인 불가 시 `REMOTE_OUTCOME_UNKNOWN`으로 중지한다.
- 배치별 확정 키와 내용 지문을 기록한다. 재시도는 미확정 건을 대조한 후 남은 건만 대상으로 한다. 재시작으로 메모리 자료가 사라졌거나 전송 내용이 달라지면 다시 검토한다. DB에서 사라진 행을 추론해 삭제하지 않는다.

## 5. 첨부 저장

1. [기존 저장 범위](desktop-preview.md)의 period·selection·group·bill·attachment를 그대로 해석한다. 계획에는 조직, 실제 대상 폴더, 원본 건수, 파일별 기관·접수번호·이름·크기, 이미 저장됨과 제외 이유를 표시한다. Rust가 발급한 `folderRef`는 선택한 계정과 디렉터리 식별값에 묶는다. 저장 폴더와 앱 내부 Git 영역은 서로 포함할 수 없다.
2. 서버가 준 경로는 사용하지 않는다. 날짜·제목과 처리번호·기관·파일명으로 각각 단일 구성 요소를 만든다. 절대경로, 드라이브·UNC, 구분자, 제어문자, `.`, `..`, `.git`, Windows 장치명·후행 점/공백을 차단한다. 길이와 NFC·대소문자 충돌은 안정된 첨부 지문 접미사로 해결해 검토 때 확정한다. 계정·원본 키·파일 업로드 번호·순번으로 지문을 만든다.
3. 승인한 루트 핸들 기준으로 각 경로를 열고 링크·reparse point·루트 교체를 거부한다. 경로 문자열 접두사 비교만으로 허용하지 않는다. `POST /util/FileDownload.do`에 Rust가 보관한 `fileUploadNo,fileSn`만 전달한다. 같은 디렉터리의 독점 임시 파일에 스트리밍하고 상태, 로그인·오류 HTML 여부, 예상 길이, SHA-256을 확인한다. 기존 파일을 덮어쓰지 않는 원자적 확정 뒤 manifest에 성공을 기록한다.
4. 동일 폴더·지문·길이·해시가 일치해야 건너뛴다. 모르는 기존 파일은 `NAME_COLLISION`, 권한·링크 문제는 `PATH_DENIED`, 공간 부족은 `DISK_FULL`이다. 중단 시 앱이 만든 임시 파일만 정리한다. 확정 직전 지문과 대상 경로를 기록해 재시작 시 파일과 대조한다. `남은 파일 다시 받기`는 동일 계정으로 다시 조회해 첨부 식별자를 확인한다. 파일이 달라졌으면 새 검토를 요구한다. 저장 과정에는 Git이나 DB 호출이 없다.

## 6. Git 설정과 명시적 게시

### 설정 화면

[기존 CLI의 Git 처리](../src/files.rs)는 사용자 경로 삭제, 강제 checkout, 전체 스테이징과 고정 main을 사용한다. 첫 실계정 버전은 설치된 시스템 Git과 앱 전용 bare 저장소를 사용한다. 사용자가 작업 중인 저장소나 다운로드 폴더에서 Git을 실행하지 않는다. 첫 지원 대상은 기존 사용법에 맞춘 GitHub.com 저장소다. 저장소 생성과 Git·선택한 인증 도구 설치는 선행 조건이다.

| 설정 | 동작 |
|---|---|
| `Git 설치 확인` | Rust가 신뢰하는 설치 위치에서 Git 실행 파일을 확인하고 버전과 사용 가능한 인증 수단을 표시한다. 미설치 시 `GIT_NOT_FOUND`와 설치 후 재검사 버튼을 제공한다. |
| `커밋 작성자` | 이름·이메일을 직접 입력한다. 공백만 있는 값, 개행·제어문자, 꺾쇠, 잘못된 이메일은 거절한다. 이 값은 커밋에 공개된다고 알린다. 해당 실행의 author·committer에만 설정하고 전역 설정을 변경하지 않는다. [Git 작성자 설정](https://git-scm.com/docs/git-config) |
| `저장소와 브랜치` | `https://github.com/OWNER/REPO.git`, `git@github.com:OWNER/REPO.git` 또는 동등한 `ssh://git@github.com/OWNER/REPO.git`을 파싱해 정규화한다. 브랜치는 직접 확인한다. 기존 원격은 선택한 브랜치가 있어야 하며 완전히 빈 원격에만 `첫 브랜치 만들기`를 별도 확인한다. |
| `HTTPS → GitHub 로그인` | [Git Credential Manager](https://docs.github.com/en/get-started/git-basics/caching-your-github-credentials-in-git)를 확인하고 사용자 클릭 시에만 GCM의 GitHub 로그인 화면을 실행한다. [설치된 GCM](https://github.com/git-ecosystem/git-credential-manager/blob/main/docs/usage.md)의 `github login` 지원을 먼저 확인한다. 인증은 GCM과 시스템 브라우저가 맡는다. 취소와 미설치·인증 오류를 구분한다. 이후 Git은 명시적으로 허용한 [credential helper](https://git-scm.com/docs/gitcredentials)만 비대화형으로 사용한다. 앱은 PAT·비밀번호를 받거나 helper의 자격 출력을 읽지 않는다. |
| `SSH → 에이전트 확인` | 이미 실행 중인 ssh-agent의 키와 검증된 known_hosts를 사용한다. 고정 OpenSSH 설정으로 `BatchMode=yes`, `IdentityFile=none`, `StrictHostKeyChecking=yes`와 공개 키 인증을 적용한다. 개인 키 경로나 암호를 받지 않는다. 미등록·변경된 호스트 키는 `SSH_HOST_UNVERIFIED`, 사용 가능한 키가 없으면 `SSH_AUTH_FAILED`로 안내한다. 앱이 호스트 키를 자동 등록하지 않는다. [OpenSSH 설정](https://man.openbsd.org/ssh_config) |
| `연결 확인 → 설정 저장` | [ls-remote](https://git-scm.com/docs/git-ls-remote)로 원격과 대상 ref를 읽는다. `작성자 설정됨`, `인증 수단 준비됨`, `원격 읽기 확인`, `게시 권한 미확인`을 따로 표시한다. 공개 저장소 읽기만으로 계정 인증 성공을 표시하지 않는다. 실제 쓰기 성공은 승인된 push 후에만 표시한다. 설정 변경 시 이전 검사와 계획을 무효화한다. |

### 입력과 실행 제한

- 원격은 허용한 호스트와 두 경로 조각만 받아 안전한 문자로 다시 구성한다. HTTPS 사용자 정보, SSH의 git 이외 사용자, 포트, 토큰, 쿼리, 프래그먼트, 인코딩된 구분자, 로컬 경로, 다른 프로토콜과 원격 helper 문법을 거절한다. 브랜치는 짧은 이름만 받고 선행 `-`, `refs/`, `HEAD`, `@`, 공백·제어문자, `..`, `@{`, `:`, 와일드카드, 빈·숨김·`.lock` 조각을 거절한다. [check-ref-format](https://git-scm.com/docs/git-check-ref-format)으로 조립된 `refs/heads/<branch>`도 검사한다.
- Rust `Command`에 고정된 실행 파일과 개별 인수만 준다. 앱 전용 경로는 계정 UUID와 설정 UUID로 만든다. 새 빈 디렉터리에 빈 템플릿으로 초기화하고 소유권, 링크, bare 여부, 로컬 설정 변조를 검사한다. [Git 실행 환경](https://git-scm.com/docs/git)을 격리해 전역·시스템 설정, 상속된 Git 변수, 임의 hooks·필터·URL 재작성·리디렉션·터미널 입력을 차단한다. 전송 방식에 필요한 OS 환경과 검증된 helper 또는 SSH 실행 파일만 허용한다. 자식 프로세스 시간 제한과 취소를 처리하고 출력은 코드로 변환한다.
- 게시 입력은 해당 계정의 저장 완료 manifest에서 선택한 파일 ID뿐이다. 다시 열 때 루트·상대경로·링크·일반 파일·길이·해시를 확인한다. 게시 경로는 `ogk/<첨부 지문>/<검증한 파일명>`으로 고정한다. 기존 원격 트리와 대소문자·정규화 충돌, 상위 파일·심볼릭 링크·서브모듈, 다른 내용의 기존 경로가 있으면 중지한다. 같은 내용은 제외한다. 파일 목록에 없는 경로와 삭제는 허용하지 않는다.

### 검토부터 복구까지

1. `git_plan`은 대상 브랜치 하나만 태그 없이 fetch한다. 원격 OID와 파일별 추가·동일·충돌, 총량, 작성자, 원격과 브랜치를 표시한다. 저장소 공개 범위를 모르면 `공개 범위 미확인`으로 표기하고 파일 내용·이름과 작성자 이메일이 공유된다는 확인을 받는다. 추가 0건이나 충돌이 있으면 실행하지 않는다.
2. 승인 후 원격 OID와 파일을 다시 확인한다. 임시 인덱스에 기준 트리(빈 원격은 빈 트리)를 읽고 검증된 핸들에서 [hash-object --no-filters](https://git-scm.com/docs/git-hash-object)로 바이트를 전달한다. [update-index --cacheinfo](https://git-scm.com/docs/git-update-index)로 승인한 일반 파일만 추가한다. `write-tree` 후 기준과의 변경 집합을 대조하고 [commit-tree](https://git-scm.com/docs/git-commit-tree)로 기준 OID를 유일한 부모로 커밋한다. 첫 커밋은 부모가 없다. 커밋 메시지에 청구 본문과 계정 정보를 넣지 않는다.
3. 로컬 커밋을 앱 내부 ref에 보존하고 작업에 기준·결과 OID를 먼저 기록한다. 원격을 재확인하고 정확히 `<commitOid>:refs/heads/<branch>` 하나만 일반 [push](https://git-scm.com/docs/git-push)한다. 강제 옵션, 전체 스테이징, 기존 작업 트리 checkout·reset·clean, 자동 병합, 경로 재귀 삭제를 하지 않는다. 원격 변경은 `GIT_DIVERGED`로 재검토한다.
4. 종료 상태와 원격 ref를 대조한다. 결과 OID가 보이면 성공, 기준과 같으면 `게시 다시 시도`에서 같은 커밋만 재전송한다. 다른 OID는 재검토, 확인 불가는 `needsReview`와 `원격 다시 확인`이다. 중복 커밋이나 재다운로드 없이 복구한다. 연결 해제 시 앱 설정만 해제하고 별도로 저장된 Git 인증은 해당 도구에서 관리한다고 안내한다.

## 7. 구현 순서와 작은 인수 시험

각 행은 모의 응답과 임시 경로로 먼저 통과시킨다. 브라우저에서 실서비스를 흉내 내는 연결 성공 화면은 인수 대상에서 제외한다.

| 순서 | 재현과 합격 기준 |
|---|---|
| 1. 모드와 계정 | 브라우저·Tauri 예시 모두 기존 7일 26건, 성동구 검색의 1건 선택·복수청구 전체 5건, 모의 저장·중지·재시도가 유지된다. 빈 실계정, 계정 추가·전환·재실행, 이전 계정 참조 거절을 확인한다. |
| 2. 보안문자와 조회 | 모의 쿠키 일치, 6자리 직접 입력, 새 이미지 전 답 거절, 12·55·88·00 후 재동의와 성공을 분리한다. 429 대기 중 후속 요청 0회, 만료 후 자동 로그인 0회, 반복 페이지에서 이전 목록 유지, 서로 다른 페이지의 같은 제목 묶음을 확인한다. 가짜 비밀 문자열이 반환값·로그·SQLite에 남지 않고 보관함 거절 시 평문 저장이 없어야 한다. |
| 3. 파일 | Git·DB 미설정에서 파일 2개 중 하나 중단 후 남은 1개만 재개한다. 로그인 HTML, 길이 불일치, 경로 이탈, 링크 교체, 동명 파일은 보존·거절한다. Git 프로세스와 DB 전송 횟수는 0이다. |
| 4. DB | 격리된 프로젝트에 기존 두 객체를 남긴 채 SQL을 적용한다. 익명 접근, 사용자 간 읽기·변조, 소유자 변경을 차단한다. 같은 사용자 두 계정의 동일 처리번호·부서와 한 처리번호의 다른 부서가 공존한다. 기간 재실행은 중복 0건, 미통지 갱신은 해당 계정만 변경, 빈 응답·배치 중단은 재조회로 대조한다. |
| 5. Git | 모의 실행기와 테스트 전용 임시 bare 원격에서 작성자만 있고 인증 없음, 빈 원격, 기존 브랜치, 무관한 파일 보존, 악성 경로·ref 거절, 원격 선행, push 실패·응답 유실 후 같은 OID 복구를 검증한다. 제품 빌드는 로컬 원격을 허용하지 않는다. |

자동 회귀는 루트에서 `cargo test --locked -p ogk --no-default-features --features desktop --lib`와 `cargo check --locked -p ogk-desktop`, `apps/desktop`에서 `npm run typecheck`, `npm test`, `npm run build`, `npm run build:tauri`로 확인한다. 외부 설정을 읽는 [기존 CLI 통합 테스트](cli-audit.md)는 자동 실행 범위에서 분리한다.

**별도 실환경 인수**에는 사용자가 승인한 테스트 계정과 격리된 대상이 필요하다. 포털은 CSRF·보안문자 음성·실제 성공 후 scui, 목록의 totalPage와 마지막 페이지, 부서 키, 두 첨부 배열 의미를 검증한다. Supabase는 실제 grants·RLS·토큰 교체·upsert 응답을 확인한다. Git은 GitHub 비공개 시험 저장소에서 GCM 로그인과 SSH agent 각각을 확인한다. macOS와 Windows에서 설치 앱의 보관함·폴더 권한·재시작 복구, GCM 설치판 동작과 한글 입력·키보드 포커스를 확인한 뒤 지원 범위를 공지한다.
