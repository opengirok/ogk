use super::*;

fn query(db: &mut Preview, account_id: &str) -> Owner {
    let (_, events) = db
        .query(QueryRequest {
            account_id: account_id.into(),
            from: "2026-12-08".into(),
            to: "2026-12-14".into(),
            generation: 1,
            idempotency_key: "query".into(),
        })
        .unwrap();
    Owner {
        account_id: account_id.into(),
        snapshot_id: events[0]["result"]["snapshotId"].as_str().unwrap().into(),
    }
}
fn group_row(db: &mut Preview, owner: &Owner) -> Value {
    let list = db
        .list(ListRequest {
            owner: owner.clone(),
            search: "성동구".into(),
            status: "all".into(),
            sort: Sort::ReceivedDesc,
            page: 1,
            page_size: 10,
        })
        .unwrap();
    assert_eq!(list["rowCount"], 3);
    list["rows"].as_array().unwrap()[1].clone()
}
fn group_plan(db: &mut Preview, owner: &Owner, row: &Value) -> PlanRef {
    let (_, events) = db
        .plan(PlanRequest {
            owner: owner.clone(),
            folder_ref: "preview".into(),
            scope: Scope::Group {
                row_id: row["rowId"].as_str().unwrap().into(),
            },
            idempotency_key: "plan".into(),
        })
        .unwrap();
    PlanRef {
        account_id: owner.account_id.clone(),
        plan_id: events[0]["result"]["planId"].as_str().unwrap().into(),
    }
}

#[test]
fn grouping_uses_title_not_database_hash_and_retains_unmatched_claims() {
    let mut db = Preview::in_memory().unwrap();
    let owner = query(&mut db, "a1");
    let title = "공공체육시설 대관료 감면 운영 현황";
    let group_member = db
        .snapshots
        .get_mut("a1")
        .unwrap()
        .claims
        .iter_mut()
        .find(|bill| bill.row.request_subject == title)
        .unwrap();
    group_member.row.group_id = Some("different-source-hash".into());
    group_member.row.request_description = "같은 제목으로 제출된 개별 본문".into();
    let row = group_row(&mut db, &owner);
    assert_eq!(row["kind"], "multi");
    assert_eq!(row["billCount"], 5);
    assert_eq!(row["matchCount"], 1);
    let selection = db
        .select(SelectRequest {
            owner: owner.clone(),
            operation: SelectionOp::Select,
            token: Some(row["matchToken"].as_str().unwrap().into()),
        })
        .unwrap();
    assert_eq!(selection["selectedBillCount"], 1);
    let group = db
        .group(GroupRequest {
            owner: owner.clone(),
            row_id: row["rowId"].as_str().unwrap().into(),
            status: "pending".into(),
            page: 1,
            page_size: 10,
        })
        .unwrap();
    assert_eq!(group["filteredBillCount"], 1);
    assert_eq!(group["billCount"], 5);
    assert_eq!(group["notice"]["completed"], 4);
    assert!(group["commonBody"].is_null());
    assert_eq!(group["rows"][0]["attachments"]["state"], "pending_notice");
    let wrong = Owner {
        account_id: "a2".into(),
        snapshot_id: owner.snapshot_id,
    };
    assert_eq!(
        db.group(GroupRequest {
            owner: wrong,
            row_id: row["rowId"].as_str().unwrap().into(),
            status: "all".into(),
            page: 1,
            page_size: 10
        })
        .unwrap_err()
        .code,
        "REF_OUT_OF_SCOPE"
    );
}

#[test]
fn download_review_restart_and_retry_record_only_remaining_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preview.sqlite3");
    let mut db = Preview::open(&path).unwrap();
    let owner = query(&mut db, "a1");
    let row = group_row(&mut db, &owner);
    let plan = group_plan(&mut db, &owner, &row);
    assert_eq!(
        db.get_plan(PlanRef {
            account_id: plan.account_id.clone(),
            plan_id: plan.plan_id.clone()
        })
        .unwrap()
        .files
        .len(),
        6
    );
    let request = || StartRequest {
        plan: PlanRef {
            account_id: plan.account_id.clone(),
            plan_id: plan.plan_id.clone(),
        },
        idempotency_key: "save-once".into(),
    };
    let (job, new) = db.start(request()).unwrap();
    assert!(new);
    assert!(!db.start(request()).unwrap().1);
    assert_eq!(db.tick("a1", &job.id).unwrap().unwrap().saved, 1);
    drop(db);
    let mut db = Preview::open(&path).unwrap();
    assert_eq!(db.get_job("a1", &job.id).unwrap().status, "interrupted");
    let (retry, _) = db
        .retry(RetryRequest {
            job: JobRef {
                account_id: "a1".into(),
                job_id: job.id,
            },
            idempotency_key: "retry-rest".into(),
        })
        .unwrap();
    assert_eq!(retry.files.len(), 5);
    for _ in 0..5 {
        db.tick("a1", &retry.id).unwrap();
    }
    assert_eq!(db.get_job("a1", &retry.id).unwrap().status, "succeeded");
    let owner = query(&mut db, "a1");
    let row = group_row(&mut db, &owner);
    let reference = group_plan(&mut db, &owner, &row);
    let plan = db.get_plan(reference).unwrap();
    assert!(plan.files.is_empty());
    assert_eq!(plan.already_saved, 6);
}

#[test]
fn a_stale_plan_cannot_save_a_file_already_completed_by_another_job() {
    let mut db = Preview::in_memory().unwrap();
    let owner = query(&mut db, "a1");
    let row = group_row(&mut db, &owner);
    let first = group_plan(&mut db, &owner, &row);
    let stale = group_plan(&mut db, &owner, &row);
    let (job, _) = db
        .start(StartRequest {
            plan: first,
            idempotency_key: "first".into(),
        })
        .unwrap();
    db.tick("a1", &job.id).unwrap();
    db.cancel(JobRef {
        account_id: "a1".into(),
        job_id: job.id,
    })
    .unwrap();
    assert_eq!(
        db.start(StartRequest {
            plan: stale,
            idempotency_key: "stale".into()
        })
        .err()
        .expect("a completed file invalidates the old plan")
        .code,
        "PLAN_CHANGED"
    );
}
