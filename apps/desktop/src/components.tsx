import { useEffect, useId, useRef, type ReactNode } from "react";
import type { Attachment, Bill, Detail, Group, Plan } from "./api/types";

const paths = {
  bills:
    "M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9ZM14 3v6h6M8 13h8M8 17h6",
  jobs: "M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l3 2",
  building:
    "M3 21h18M5 21V5l9-2v18M14 9h5v12M8.5 8h2M8.5 12h2M8.5 16h2M17 12v.5M17 16v.5",
  groups: "M4 7 12 3l8 4-8 4ZM4 12l8 4 8-4M4 17l8 4 8-4",
  download: "M12 3v12m-5-5 5 5 5-5M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4",
  search: "M17.5 10.5a7 7 0 1 1-14 0 7 7 0 0 1 14 0ZM16 16l5 5",
  left: "m15 6-6 6 6 6",
  right: "m9 6 6 6-6 6",
  close: "m6 6 12 12M6 18 18 6",
  clip: "m20 11-8.5 8.5a5.3 5.3 0 1 1-7.5-7.5l9-9a3.5 3.5 0 0 1 5 5l-9 9a1.7 1.7 0 0 1-2.4-2.4l8-8",
  folder: "M3 7q0-2 2-2h5l2 2h7q2 0 2 2v9q0 2-2 2H5q-2 0-2-2ZM3 10h18",
  refresh: "M21 11a9 9 0 1 0-2.6 7.4M21 5v6h-6",
  settings: "M4 6h16M4 12h16M4 18h16M8 4v4m8 2v4m-7 2v4",
};
export function Icon({
  name,
  size = 17,
}: {
  name: keyof typeof paths;
  size?: number;
}) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.75"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={paths[name]} />
    </svg>
  );
}
export function Logo() {
  return (
    <div className="brand">
      <svg width="32" height="32" viewBox="0 0 34 34" aria-hidden="true">
        <path fill="#172f44" d="M3 9.5 16.8 16l14-6.5v14.8l-14 6.8L3 24.3Z" />
        <path fill="#0b9887" d="M3 6.8 16.8.6l14 6.2-14 6.5Z" />
        <path fill="#20b7a3" d="m16.8 16 14-6.5v7.2l-14 6.8Z" />
      </svg>
      <b>OGK</b>
    </div>
  );
}
export function Badge({
  tone,
  children,
}: {
  tone: string;
  children: ReactNode;
}) {
  return <span className={"badge " + tone}>{children}</span>;
}
export function Status({ bill }: { bill: Bill }) {
  return <Badge tone={bill.status}>{bill.statusLabel}</Badge>;
}
export function date(value: string | null) {
  return value ? value.replaceAll("-", ". ") + "." : "—";
}
export function bytes(value: number) {
  return value >= 1048576
    ? (value / 1048576).toFixed(1) + " MB"
    : Math.round(value / 1024) + " KB";
}
export function FileList({
  files,
  save,
}: {
  files: (Attachment & { agency?: string; registrationNumber?: string })[];
  save?: (id: string) => void;
}) {
  return (
    <ul className="file-list">
      {files.map((file) => (
        <li key={file.id}>
          <span className={"extension " + file.name.split(".").at(-1)}>
            {file.name.split(".").at(-1)?.toUpperCase()}
          </span>
          <div className="fill">
            <strong>{file.name}</strong>
            <small>
              {[file.agency, file.registrationNumber, bytes(file.bytes)]
                .filter(Boolean)
                .join(" · ")}
            </small>
          </div>
          {save && (
            <button
              className="icon"
              aria-label={file.name + " 저장"}
              onClick={() => save(file.id)}
            >
              <Icon name="download" />
            </button>
          )}
        </li>
      ))}
    </ul>
  );
}
const states: Record<string, string> = {
  none: "첨부 없음",
  pending_notice: "미통지",
  restricted: "접근 제한",
  unavailable: "확인 필요",
  unqueried: "상세에서 확인",
};
export function attachmentLabel(b: Bill) {
  return b.attachments.state === "available"
    ? b.attachments.count + "개"
    : (states[b.attachments.state] ?? "미확인");
}

export function NoticeSummary({
  group,
  live,
}: {
  group: Group;
  live?: boolean;
}) {
  const segments = [
    { label: "공개", tone: "open", count: group.decisionCounts.open },
    {
      label: "부분 공개",
      tone: "partial",
      count: group.decisionCounts.partial,
    },
    { label: "비공개", tone: "closed", count: group.decisionCounts.closed },
    { label: "기타 통지", tone: "other", count: group.otherDecisions },
    { label: "미통지", tone: "pending", count: group.notice.pending },
    { label: "확인 필요", tone: "other", count: group.notice.unknown },
  ].filter((item) => item.count > 0);
  let offset = 0;
  return (
    <div className="progress-summary">
      <div className="between wrap">
        <strong>
          통지 완료 {group.notice.completed} / {group.billCount}건
        </strong>
        <small>
          {live
            ? "첨부는 청구별 상세 또는 저장 검토에서 확인"
            : "저장 가능한 첨부 " + group.attachmentCount + "개"}
        </small>
      </div>
      <svg
        className="notice-bar"
        viewBox={"0 0 " + group.billCount + " 1"}
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        {segments.map(({ label, tone, count }) => {
          const left = offset;
          offset += count;
          return (
            <rect
              key={label}
              className={tone}
              x={left}
              y="0"
              width={count}
              height="1"
            />
          );
        })}
      </svg>
      <div className="notice-legend row wrap">
        {segments.map(({ label, tone, count }) => (
          <small className={tone} key={label}>
            <i />
            {label} {count}
          </small>
        ))}
      </div>
    </div>
  );
}

export function BillDetail({
  bill,
  close,
  save,
  saveFile,
  dialog = false,
}: {
  bill: Detail;
  close?: () => void;
  save: () => void;
  saveFile: (id: string) => void;
  dialog?: boolean;
}) {
  return (
    <article
      className={dialog ? "dialog-detail" : "detail scroller"}
      aria-label="청구 상세"
    >
      <div className="between">
        <div className="row">
          <Status bill={bill} />
          <small>접수번호 {bill.registrationNumber}</small>
        </div>
        {close && (
          <button className="icon" aria-label="상세 닫기" onClick={close}>
            <Icon name="close" />
          </button>
        )}
      </div>
      {!dialog && <h2>{bill.title}</h2>}
      <p className="institution row">
        <Icon name="building" />
        {bill.agency} {bill.deptName}
      </p>
      <dl className="metadata">
        <div>
          <dt>접수일</dt>
          <dd>{date(bill.receivedDate)}</dd>
        </div>
        <div>
          <dt>통지일</dt>
          <dd>{date(bill.noticeDate)}</dd>
        </div>
      </dl>
      {bill.resultSummary && (
        <section className="body-section">
          <h3>처리 결과</h3>
          <p>{bill.resultSummary}</p>
        </section>
      )}
      {bill.body && (
        <details className="request">
          <summary>청구 내용</summary>
          <p>{bill.body}</p>
        </details>
      )}
      <section className="files">
        <div className="between">
          <h3>
            첨부 파일{" "}
            {bill.files.length > 0 && (
              <span className="accent">{bill.files.length}</span>
            )}
          </h3>
          {bill.attachments.state === "available" && (
            <button className="link" onClick={save}>
              <Icon name="download" />
              {dialog ? "이 청구 첨부 저장" : "모두 저장"}
            </button>
          )}
        </div>
        {bill.attachments.state === "available" ? (
          <FileList files={bill.files} save={saveFile} />
        ) : (
          <p className="empty compact-empty">{attachmentLabel(bill)}</p>
        )}
      </section>
    </article>
  );
}

export function Modal({
  title,
  children,
  close,
}: {
  title: string;
  children: ReactNode;
  close: () => void;
}) {
  const element = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useEffect(() => {
    const dialog = element.current;
    const focus = document.activeElement;
    dialog?.showModal();
    return () => {
      dialog?.close();
      if (focus instanceof HTMLElement && focus.isConnected) focus.focus();
    };
  }, []);
  return (
    <dialog
      ref={element}
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
    >
      <div className="between modal-heading">
        <h2 id={titleId}>{title}</h2>
        <button className="icon" aria-label="닫기" onClick={close}>
          <Icon name="close" />
        </button>
      </div>
      <div className="modal-body">{children}</div>
    </dialog>
  );
}

export function PlanReview({
  plan,
  organization,
  live,
  busy,
  close,
  start,
}: {
  plan: Plan;
  organization?: string;
  live?: boolean;
  busy: boolean;
  close: () => void;
  start: () => void;
}) {
  return (
    <div className="stack">
      <div>
        <strong>{plan.title}</strong>
        {organization && <p className="muted">{organization}</p>}
        <p className="row muted">
          <Icon name="folder" />
          {plan.folder}
        </p>
      </div>
      <dl className="note tally">
        <div>
          <dt>검토한 청구</dt>
          <dd>{plan.billCount}건</dd>
        </div>
        <div>
          <dt>저장할 파일</dt>
          <dd className="accent">{plan.files.length}개</dd>
        </div>
        <div>
          <dt>기존 파일 건너뜀</dt>
          <dd>{plan.alreadySaved}개</dd>
        </div>
        <div>
          <dt>첨부를 저장할 수 없는 청구</dt>
          <dd>{plan.excluded.length}건</dd>
        </div>
      </dl>
      {!!plan.excluded.length && (
        <details>
          <summary>제외 사유 확인</summary>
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
      {!!plan.files.length && (
        <details open={plan.files.length <= 3}>
          <summary>저장할 파일 {plan.files.length}개</summary>
          <FileList files={plan.files} />
        </details>
      )}
      {!live && (
        <p className="muted">
          미리보기에서는 실제 파일 대신 작업 결과를 기록합니다.
        </p>
      )}
      <div className="actions">
        <button className="btn" onClick={close}>
          취소
        </button>
        <button
          className="btn primary"
          disabled={busy || !plan.files.length}
          onClick={start}
        >
          {busy ? "시작하는 중…" : plan.files.length + "개 저장 시작"}
        </button>
      </div>
    </div>
  );
}
