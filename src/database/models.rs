use crypto::digest::Digest;
use crypto::sha1::Sha1;

use crate::client::DtlVo;

pub use ogk_core::schema::BillRow;

pub fn from_portal(bill: &DtlVo) -> BillRow {
    let group_id = create_group_id(&bill.rqestSj, &bill.rqestCn);

    let mut result_description: Option<String> = None;
    if !bill.decsnCn.is_empty() {
        result_description = Some(bill.decsnCn.clone());
    } else if !bill.clsdrResnCn.is_empty() {
        result_description = Some(bill.clsdrResnCn.clone());
    }

    let open_date: String = if bill.othbcOprtnDt.is_empty() {
        if bill.othbcPrearngeDt.is_empty() {
            format!("")
        } else {
            bill.othbcPrearngeDt.clone()
        }
    } else {
        bill.othbcOprtnDt.clone()
    };

    BillRow {
        group_id: Some(group_id),
        notice_date: Some(bill.nticeDt.clone()),
        dept_sn: Some(bill.deptSn.clone()),
        open_date: Some(open_date.replace(".", "-")),
        open_date_reason: Some(bill.othbcDtApnResnNm.clone()),
        open_status: Some(bill.insttRqestProcStNm.clone()),
        open_status_code: Some(bill.insttRqestProcStCd.clone()),
        open_type: Some(bill.othbcSeNm.clone()),
        proc_org_dept_code: Some(bill.opetrDeptCd.clone()),
        proc_org_dept_name: Some(bill.opetrDeptNm.clone()),
        proc_org_dept_phone: Some(bill.opetrCbleTelno.clone()),
        proc_org_name: Some(bill.prcsInsttNm.clone()),
        proc_org_full_name: Some(bill.prcsFullInsttNm.clone()),
        proc_person_class: Some(bill.opetrClsfNm.clone()),
        proc_person_name: Some(bill.opetrFnm.clone()),
        registration_number: bill.rqestRceptNo.clone(),
        registration_proc_number: bill.rqestProcRegstrNo.clone(),
        request_date: bill.rqestDt.replace(".", "-").clone(),
        request_description: bill.rqestCn.clone(),
        request_subject: bill.rqestSj.clone(),

        result_description: result_description,
        open_file_method: Some(bill.othbcStleSeNm.clone()),

        sanction_checker_class: Some(bill.chckerClsfNm.clone()),
        sanction_checker_name: Some(bill.chckerFnm.clone()),
        sanction_drafter_name: Some(bill.drafterFnm.clone()),
        sanction_drafter_class: Some(bill.drafterClsfNm.clone()),
        sanction_dcaner_name: Some(bill.dcanerFnm.clone()),
        sanction_dcaner_class: Some(bill.dcanerClsfNm.clone()),
        sanction_dcrber_name: Some(bill.dcrberFnm.clone()),
        sanction_dcrber_class: Some(bill.dcrberClsfNm.clone()),

        transfered_org_name: Some(bill.trnsfInsttNmCn.clone()),

        user_id: bill.mberId.to_owned(),
    }
}

fn create_group_id(rqest_sj: &str, rqest_cn: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.input_str(format!("{}_{}", rqest_sj, rqest_cn).as_str());
    hasher.result_str()
}
