# OGK Desktop 미리보기 실행

가상 조직의 청구 내역, 동일 제목의 복수청구, 청구별 처리 결과와 첨부를 조회할 수 있다. 저장 검토에서 대상을 확인한 뒤 실행하면 작업 기록에 진행률과 결과가 나타난다. 저장은 시뮬레이션으로 진행되며 실제 포털 계정이나 Supabase 자격 증명이 필요 없다.

## 실행

웹 미리보기의 기본 포트는 `1420`이다.

```sh
cd apps/desktop
npm ci
npm run dev
```

Tauri 창에서 같은 흐름을 실행하려면 해당 OS의 Tauri 개발 도구와 Rust `1.100.1`을 사용한다. 앱이 만드는 `preview.sqlite3`에는 예시 청구와 작업 이력이 남는다. 브라우저 미리보기의 이력은 세션 메모리에 보관한다. [OS별 개발 도구](https://v2.tauri.app/start/prerequisites/)

```sh
cd apps/desktop
npm run tauri -- dev
```

## 스키마와 저장 범위

- 가상 데이터는 [OGK `BillRow` 스키마](../src/schema.rs)의 필드명을 그대로 사용한다. Rust 백엔드는 [로컬 SQLite 테이블](../src/preview/schema.sql)에 계정, 처리등록번호, 부서 번호를 기준으로 청구를 저장하고 각 원본 청구를 첨부와 연결한다. 포털 화면에 표시하는 번호는 별도의 접수번호다. [Supabase의 `bills` 정의](supabase.md#L10)
- 복수청구 행은 선택한 계정과 조회 기간 안에서 동일 제목을 모아 만든다. 데이터베이스의 `group_id`는 원본 필드로 보존한다. 기관이나 상태로 검색하면 목록에서 일치 건수를 알려주고, 상세는 같은 제목의 전체 청구 결과를 읽는다.
- `파일 저장`에서 체크한 원본 청구나 조회 기간 전체를 선택한다. 복수청구 상세의 `전체 첨부 저장`은 상세 필터에 관계없이 같은 제목의 모든 청구를 검토한다. 저장을 완료한 첨부는 다음 검토에서 건너뛴다. 작업 중지 후 작업 기록의 `남은 파일 다시 받기`로 미완료 대상만 이어갈 수 있다.

## 확인 명령

```sh
cargo test --locked -p ogk --no-default-features --features desktop --lib
cd apps/desktop
npm run typecheck
npm test
npm run build
```

브라우저와 Tauri가 공유하는 요청·응답 형태는 [IPC 계약 예제](fixtures/desktop-ipc-v1.json)를 참고한다. 실제 계정 연결, 파일 스트리밍 및 외부 연동은 [전체 설계의 다음 단계](implementation-readiness.md#구현-순서와-완료-기준)에서 다룬다.

Apple Silicon에서 macOS 개발용 `.app`을 빌드하고, 로컬 WKWebView에서 복수청구의 첨부 6개를 저장하는 시뮬레이션이 SQLite 작업 이력에 완료로 남는 것을 확인했다. 브라우저에서도 계정 전환, 검색 결과 유지, 첨부 저장 검토, 작업 중지·재시도와 중복 방지를 확인했다. Windows 설치와 macOS 배포 서명은 배포 검증 단계에서 확인한다.
