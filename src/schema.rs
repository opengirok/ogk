#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct BillRow {
    pub registration_number: String,
    pub registration_proc_number: String,
    pub group_id: Option<String>,

    pub proc_org_dept_code: Option<String>,
    pub proc_org_dept_phone: Option<String>,
    pub proc_org_dept_name: Option<String>,
    pub proc_org_name: Option<String>,
    pub proc_org_full_name: Option<String>,
    pub proc_person_class: Option<String>,
    pub proc_person_name: Option<String>,

    pub dept_sn: Option<String>,
    pub open_type: Option<String>,
    pub open_status: Option<String>,
    pub open_status_code: Option<String>,
    pub open_date: Option<String>,
    pub open_date_reason: Option<String>,
    pub open_file_method: Option<String>,
    pub notice_date: Option<String>,

    pub request_date: String,
    pub request_subject: String,
    pub request_description: String,
    pub result_description: Option<String>,
    pub transfered_org_name: Option<String>,

    pub sanction_checker_name: Option<String>,
    pub sanction_checker_class: Option<String>,
    pub sanction_drafter_name: Option<String>,
    pub sanction_drafter_class: Option<String>,
    pub sanction_dcaner_name: Option<String>,
    pub sanction_dcaner_class: Option<String>,
    pub sanction_dcrber_name: Option<String>,
    pub sanction_dcrber_class: Option<String>,

    pub user_id: String,
}

#[allow(non_snake_case)]
#[derive(Clone, Default, serde::Deserialize, serde::Serialize, Debug)]
#[cfg_attr(feature = "desktop", serde(default))]
pub struct PortalBill {
    pub deptSn: String, // 파일 여부

    pub clsdrResnCn: String, // *비공개내용
    pub clsdrResnNm: String, // *비공개제목

    pub chckerClsfNm: String,  // 결재정보 - 검토자 이름
    pub chckerFnm: String,     // 결재정보 - 검토자 이름
    pub dcrberFnm: String,     // 결재정보 - 전결자 이름
    pub dcrberClsfNm: String,  // 결재정보 - 전결자 직급/직위
    pub dcanerFnm: String,     // 결재정보 - 대결자 이름
    pub dcanerClsfNm: String,  // 결재정보 - 대결자 직급/직위
    pub drafterFnm: String,    // 결재정보 - 기안자 이름
    pub drafterClsfNm: String, // 결재정보 - 기안자 직급/직위
    pub sanctnDocNo: String,   // 결재정보 - 문서 번호

    // pub sanctnerClsfNm: String,   // 결재정보 - 기안자 직위/직급
    // pub sanctnerFnm: String,      // 결재권자 이름
    // pub sanctnerDt: String,       // 결재일자 이름
    // pub sanctnerRequstDt: String, // 결재 요청 일자
    pub decsnCn: String,        // 공개내용/이송사유 ex)
    pub trnsfInsttNmCn: String, // 이송 기관

    // pub feeRdcxptResnCd: String, // 수수료 감면 코드?
    // pub feeRdcxptResnNm: String, // 수수료 감면 사유?
    // pub feeRdcxptYn: String,     // 수수료 감면 여부?
    // pub feeSumAmt: String,       // 수수료
    pub opetrId: String,        // *처리기관 내 ID
    pub opetrFnm: String,       // *처리기관 처리자 이름
    pub opetrDeptCd: String,    // *처리기관 처리과 코드
    pub opetrDeptNm: String,    // *처리기관 처리과 이름
    pub opetrClsfCd: String,    // *처리기관 처리자 직위/직급 코드
    pub opetrClsfNm: String,    // *처리기관 처리자 직위/직급
    pub opetrCbleTelno: String, // *처리기관 처리

    pub othinstSmtmProcessYn: String,
    pub othbcDtApnResnNm: String, // *공개일시 지정 사유 ex) 수수료납부 완료후 바로 공개
    pub othbcOprtnDt: String,     // *공개 일시
    // pub othbcInfoCnfirmDt: String, // *공개자료 열람 일시
    pub othbcSeNm: String,       // 공개여부 ex) 공개
    pub othbcStleSeNm: String,   // 공개방법 - 교부형태 ex) 전자파일
    pub othbcPrearngeDt: String, // *공개 일시

    pub recptMthSeNm: String,   // 공개방법 - 교부방법 ex) 정보통신망
    pub recptnServerId: String, //

    // pub nticeCnfirmDt: String, // *결정통지 열람일시
    pub nticeDt: String, // *공개일시

    pub insttAddr: String,          // 처리기관 주소
    pub insttRqestProcStCd: String, // 처리상태 코드 ex) 143
    pub insttRqestProcStNm: String, // 처리상태명 ex) 공개완료

    pub mberId: String, // 사용자이름 // ex) opengirok

    // pub procCd: String,             // [empty]
    pub prcsInsttCd: String,        // *처리기관 코드 ex) 6110000
    pub prcsInsttNm: String,        // *처리기관 이름 short ver ex) 서울특별시
    pub prcsFullInsttNm: String,    // *처리기관 이름 long ver
    pub procCn: String,             // 통지 결과 상태
    pub procDt: String,             // 통지 일자
    pub procRegstrNo: String,       // *세부 페이지 요청에 필요한 번호
    pub procDeptCbleTelno: String,  // *처리기관 전화번호
    pub procUserEmailAdres: String, // 처리자 전자우편

    pub rceptDt: String,          // 접수일자 ex)  2020.09.12
    pub rqestCn: String,          // 청구내용 ex)
    pub rqestDt: String,          // 청구내용 ex)
    pub rqestFullInsttNm: String, // ex) 요청기관 이름 full ver. - 고용노동부 최저임금위원회
    pub rqestInsttCd: String,     // 요청기관 코드 ex) 1492865
    pub rqestInsttNm: String,     // ex) 요청기관 이름 short ver. - 최저임금위원회

    pub rqestProcRegstrNo: String, // 처리번호 * 세부 페이지 요청에 필요한 번호
    pub rqestRceptNo: String,      // 접수번호 * 세부 페이지 요청에 필요한 번호
    pub rqestSj: String,           // 요청 제목 ex) 최저임금 위원회 회의록 및 속기록 (JE)
}

impl BillRow {
    pub fn from_portal(bill: &PortalBill, group_id: Option<String>) -> Self {
        let mut result_description: Option<String> = None;
        if !bill.decsnCn.is_empty() {
            result_description = Some(bill.decsnCn.clone());
        } else if !bill.clsdrResnCn.is_empty() {
            result_description = Some(bill.clsdrResnCn.clone());
        }

        let open_date: String = if bill.othbcOprtnDt.is_empty() {
            if bill.othbcPrearngeDt.is_empty() {
                String::new()
            } else {
                bill.othbcPrearngeDt.clone()
            }
        } else {
            bill.othbcOprtnDt.clone()
        };

        BillRow {
            group_id: group_id,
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
            request_date: bill.rqestDt.replace(".", "-"),
            request_description: bill.rqestCn.clone(),
            request_subject: bill.rqestSj.clone(),

            result_description,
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

            user_id: bill.mberId.clone(),
        }
    }
}
