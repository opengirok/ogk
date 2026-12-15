import assert from "node:assert/strict";
import { test } from "node:test";
import contract from "../../../../docs/fixtures/desktop-ipc-v1.json" with { type: "json" };
import { makeFixture } from "./fixture.ts";
import type { Finished } from "./types.ts";

const fixture = (id: string) => contract.cases.find((c) => c.id === id)!;

test("OGK schema fixture forms a complete comparison across a filtered list", async () => {
  const api = makeFixture();
  const events = new Map<string, Finished>();
  await api.subscribe((e) => {
    if (e.kind === "finished") events.set(e.jobId, e);
  });
  const query = fixture("query-recent-seven-days");
  const request = query.request as Parameters<typeof api.query>[0];
  const { jobId } = await api.query(request);
  const result = events.get(jobId)?.result;
  assert.ok(result?.kind === "query");
  assert.equal(result.requestCount, 26);
  const owner = { accountId: request.accountId, snapshotId: result.snapshotId };
  const list = await api.list({
    ...owner,
    search: "성동구",
    status: "all",
    sort: "received_desc",
    page: 1,
    pageSize: 10,
  });
  assert.equal(list.rowCount, 3);
  const row = list.rows[1];
  assert.ok(row.kind === "multi");
  assert.equal(row.billCount, 5);
  assert.equal(row.matchCount, 1);
  assert.equal(
    (await api.select({ ...owner, operation: "select", token: row.matchToken }))
      .selectedBillCount,
    1,
  );
  const group = await api.group({
    ...owner,
    rowId: row.rowId,
    status: "pending",
    page: 1,
    pageSize: 10,
  });
  assert.equal(group.filteredBillCount, 1);
  assert.equal(group.rows[0].agency, "서울특별시 종로구");
  assert.equal(group.billCount, 5);
  await assert.rejects(
    api.group({
      ...owner,
      accountId: "a2",
      rowId: row.rowId,
      status: "all",
      page: 1,
      pageSize: 10,
    }),
    { code: "REF_OUT_OF_SCOPE" },
  );
});

test("review freezes candidate attachments and retry saves the remaining demo files", async () => {
  const api = makeFixture();
  const events = new Map<string, Finished>();
  await api.subscribe((e) => {
    if (e.kind === "finished") events.set(e.jobId, e);
  });
  const { jobId: query } = await api.query({
    accountId: "a1",
    from: "2026-12-08",
    to: "2026-12-14",
    generation: 1,
    idempotencyKey: "query",
  });
  const data = events.get(query)!.result;
  assert.ok(data.kind === "query");
  const owner = { accountId: "a1", snapshotId: data.snapshotId };
  const list = await api.list({
    ...owner,
    search: "감면 운영 현황",
    status: "all",
    sort: "received_desc",
    page: 1,
    pageSize: 10,
  });
  const { jobId: review } = await api.plan({
    ...owner,
    scope: { kind: "group", rowId: list.rows[0].rowId },
    folderRef: "preview",
    idempotencyKey: "plan",
  });
  const reviewed = events.get(review)!.result;
  assert.ok(reviewed.kind === "download_plan");
  const req = {
    accountId: "a1",
    planId: reviewed.planId,
    idempotencyKey: "save",
  };
  const plan = await api.getPlan(req);
  assert.equal(plan.files.length, 6);
  assert.equal(plan.excluded.length, 2);
  const { jobId: staleReview } = await api.plan({
    ...owner,
    scope: { kind: "group", rowId: list.rows[0].rowId },
    folderRef: "preview",
    idempotencyKey: "stale-review",
  });
  const stale = events.get(staleReview)?.result;
  assert.ok(stale?.kind === "download_plan");
  const { jobId } = await api.start(req);
  assert.equal((await api.start(req)).jobId, jobId);
  let unsubscribe = () => {};
  await new Promise<void>((resolve) => {
    void api
      .subscribe((event) => {
        if (event.kind === "progress" && event.jobId === jobId) resolve();
      })
      .then((stop) => {
        unsubscribe = stop;
      });
  });
  unsubscribe();
  const cancelled = await api.cancel({ accountId: "a1", jobId });
  assert.equal(cancelled.status, "cancelled");
  assert.equal(cancelled.saved, 1);
  await assert.rejects(
    api.start({
      accountId: "a1",
      planId: stale.planId,
      idempotencyKey: "outdated",
    }),
    { code: "PLAN_CHANGED" },
  );
  const retry = await api.retry({
    accountId: "a1",
    jobId,
    idempotencyKey: "retry",
  });
  assert.equal(
    (await api.job({ accountId: "a1", jobId: retry.jobId })).files.length,
    5,
  );
  await api.cancel({ accountId: "a1", jobId: retry.jobId });
});
