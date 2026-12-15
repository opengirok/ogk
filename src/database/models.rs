use crypto::digest::Digest;
use crypto::sha1::Sha1;

use crate::client::DtlVo;

pub use ogk_core::schema::BillRow;

pub fn from_portal(bill: &DtlVo) -> BillRow {
    BillRow::from_portal(bill, Some(create_group_id(&bill.rqestSj, &bill.rqestCn)))
}

fn create_group_id(rqest_sj: &str, rqest_cn: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.input_str(format!("{}_{}", rqest_sj, rqest_cn).as_str());
    hasher.result_str()
}
