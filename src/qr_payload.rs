//! Reproduces the XiaoMenTong APP's resident elevator QR payload.
//!
//! Reverse engineered from classes4.dex:
//!   MessegeUtil.createNewQRcodeOther / getFloorOpenNumStr / bitSecret /
//!   getNumToHexString / getEndDateTime / stringToMd5 / newCheckSum
//!   AESCrypt: AES-256-CBC, key = SHA256("xiaomentong@AAbbCCddEEff1123"), IV = 0
//!
//! Verified byte-for-byte against a real sample:
//!   $OPEN,020004,1001,1,0,0,2612010154,1069786,N,N,859A09A590A66BAC*12

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use base64::Engine;
use md5::Digest as Md5Digest;
use sha2::{Digest as Sha2Digest, Sha256};

type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;

const AES_PASSPHRASE: &str = "xiaomentong@AAbbCCddEEff1123";

/// All raw fields the APP reads from xiaoqu_info[0].
#[derive(Debug, Clone)]
pub struct QrFields {
    pub card_pwd: String,   // CardPwd (AES-encrypted, base64)
    pub lcqx: String,       // floor permission, e.g. "11" or "10,11"
    pub ewm_dy: String,     // ewmCode.dy (elevator number), e.g. "1"
    pub ewm_mj: String,     // ewmCode.mj (door number), often ""
    pub fangjian: String,   // room, e.g. "1001"
    pub user_id: String,    // user_id, e.g. "1069786"
    pub call_method: String,// call_method, e.g. "2"
    pub minutes: i64,       // validity in minutes (APP uses fixed 30)
}

/// Decrypt CardPwd -> psw (space-separated hex string).
fn decrypt_card_pwd(card_pwd: &str) -> anyhow::Result<String> {
    let mut hasher = Sha256::new();
    hasher.update(AES_PASSPHRASE.as_bytes());
    let key = hasher.finalize();
    let iv = [0u8; 16];
    let raw = base64::engine::general_purpose::STANDARD.decode(card_pwd.trim())?;
    let mut buf = raw.clone();
    let decrypted = Aes256CbcDec::new((&key).into(), (&iv).into())
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .map_err(|_| anyhow::anyhow!("AES decrypt failed"))?;
    Ok(String::from_utf8(decrypted.to_vec())?)
}

/// Java Integer.toHexString(int).toUpperCase() on a decimal string.
fn num_to_hex(s: &str) -> String {
    let n: i64 = s.trim().parse().unwrap_or(0);
    format!("{:X}", n as u32)
}

/// bitSecret(int[]) -> Vec<u8>
fn bit_secret(floors: &[i64]) -> Vec<u8> {
    if floors.is_empty() {
        return Vec::new();
    }
    let max = *floors.iter().max().unwrap();
    let mut n = (max / 8) as usize;
    if max % 8 != 0 {
        n += 1;
    }
    if n == 0 {
        n = 1;
    }
    let mut bits = vec!['0'; n * 8];
    for &f in floors {
        let f = if f <= 0 { 1 } else { f } as usize;
        if f - 1 < bits.len() {
            bits[f - 1] = '1';
        }
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let chunk: String = bits[i * 8..(i + 1) * 8].iter().rev().collect();
        out.push(u8::from_str_radix(&chunk, 2).unwrap_or(0));
    }
    out
}

fn parse_floors(s: &str) -> Vec<i64> {
    s.split(|c| c == ',' || c == ' ')
        .filter_map(|x| x.trim().parse::<i64>().ok())
        .collect()
}

/// getFloorOpenNumStr(p2, floors)
fn floor_open_num_str(prefix: &str, floors_str: &str) -> String {
    let floors = parse_floors(floors_str);
    let hex = bit_secret(&floors)
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<String>();
    if prefix == "03" || prefix == "3" {
        return "0300".to_string();
    }
    let mut p2 = prefix.to_string();
    if p2.len() < 2 {
        p2.insert(0, '0');
    }
    format!("{}{}", p2, hex)
}

/// getEndDateTime("", minutes).substring(2,12) -> yyMMddHHmm
fn end_time_field(now: &chrono::DateTime<chrono::Local>, minutes: i64) -> String {
    let t = *now + chrono::Duration::minutes(minutes);
    t.format("%Y%m%d%H%M%S").to_string()[2..12].to_string()
}

/// newCheckSum: XOR of every char code, uppercase hex, min 2 digits.
fn new_check_sum(s: &str) -> String {
    let mut x = 0u32;
    for c in s.chars() {
        x ^= c as u32;
    }
    let h = format!("{:X}", x);
    if h.len() < 2 {
        format!("0{}", h)
    } else {
        h
    }
}

/// Build the QR payload, e.g. `$OPEN,020004,1001,1,0,0,2612010154,1069786,N,N,859A...*12\r\n`.
/// `now` is injectable so the algorithm is unit-testable against a fixed sample.
pub fn build_payload(f: &QrFields, now: &chrono::DateTime<chrono::Local>) -> anyhow::Result<String> {
    let psw = decrypt_card_pwd(&f.card_pwd)?;

    // initQrcode -> createNewQRcode("", minutes, floor, callType, psw,
    //                elevatorNum, doorNum, roomNum, userId, "N", "N")
    // The APP passes a fixed "30" minutes from the popup constructor.
    let minutes = if f.minutes > 0 { f.minutes } else { 30 };
    let prefix = if f.call_method.is_empty() || f.call_method == "0" {
        "2"
    } else {
        f.call_method.as_str()
    };

    let floor_open = floor_open_num_str(prefix, &f.lcqx);
    let p9 = num_to_hex(&f.ewm_dy);
    let p10 = if f.ewm_mj.is_empty() {
        "0".to_string()
    } else {
        num_to_hex(&f.ewm_mj)
    };

    // createNewQRcodeOther body (before OPEN, insert and md5 append)
    let mut body = String::new();
    body.push_str(&floor_open);
    body.push(',');
    body.push_str(&f.fangjian);
    body.push(',');
    body.push_str(&p9);
    body.push(',');
    body.push_str(&p10);
    body.push(',');
    body.push_str("0,"); // p4 empty -> "0"
    body.push_str(&end_time_field(now, minutes));
    body.push(',');
    body.push_str(&f.user_id);
    body.push_str(",N,N");

    // sign = MD5((psw_no_spaces_upper + "0000" + body).toUpperCase())[0..16]
    let sign_input = format!(
        "{}{}{}",
        psw.replace(' ', "").to_uppercase(),
        "0000",
        body
    )
    .to_uppercase();
    let mut hasher = md5::Md5::new();
    hasher.update(sign_input.as_bytes());
    let sign = format!("{:x}", hasher.finalize()).to_uppercase();
    let sign16 = sign[0..16].to_string();

    // v0_2.append(",").append(md5[0:16]); v0_2.insert(0, "OPEN,")
    let payload_core = format!("OPEN,{},{}", body, sign16);
    let checksum = new_check_sum(&payload_core);
    Ok(format!("${}*{}\r\n", payload_core, checksum))
}

/// Extra fields that the APP adds for a VISITOR QR payload.
///
/// Reverse engineered from `VisitorQRCodeFragment` -> `ShowVisitorQrcodeFragment`
/// -> `QRCodeUtil.createNewQRcode` -> `MessegeUtil.createNewQRcodeOther`.
///
/// A visitor QR uses the same `$OPEN,...` protocol as a resident QR, but:
///   * field 5 is a START time (`sTime`) instead of the literal "0",
///     derived from the visitor index response's `yxq_time` minus 10 minutes;
///   * field 6 is the END time (`now + minutes`);
///   * fields 7-9 carry `index`, `times`, `"N"` instead of `userId, N, N`;
///   * the APP uppercases the whole payload before computing MD5.
#[derive(Debug, Clone)]
pub struct VisitorFields {
    pub base: QrFields,
    /// Visitor index returned by `Version.GetVisitorIndex`, as `circle + indexes`.
    pub index: String,
    /// Number of allowed uses.
    pub times: String,
    /// Start time string (yyyyMMddHHmmss) = (end_time - 10 minutes).
    pub start_time: String,
}

/// Build a visitor QR payload, e.g.
/// `$OPEN,020004,1001,1,0,2612010020,2612010154,126243,2,N,XXXX*CS`
pub fn build_visitor_payload(f: &VisitorFields, now: &chrono::DateTime<chrono::Local>) -> anyhow::Result<String> {
    let psw = decrypt_card_pwd(&f.base.card_pwd)?;
    let minutes = if f.base.minutes > 0 { f.base.minutes } else { 30 };

    let prefix = if f.base.call_method.is_empty() || f.base.call_method == "0" {
        "2"
    } else {
        f.base.call_method.as_str()
    };
    let floor_open = floor_open_num_str(prefix, &f.base.lcqx);
    let p_elev = num_to_hex(&f.base.ewm_dy);
    let p_door = if f.base.ewm_mj.is_empty() {
        "0".to_string()
    } else {
        num_to_hex(&f.base.ewm_mj)
    };

    // APP visitor branch: sTime (start) is provided, so createNewQRcodeOther
    // appends BOTH start.substring(2,12) and end.substring(2,12).
    let start_field = if f.start_time.len() >= 12 {
        f.start_time[2..12].to_string()
    } else {
        String::new()
    };
    // QRCodeUtil.createNewQRcode: index = Integer.parseInt(index) + 10
    let index_plus10 = f.index.parse::<i64>().map(|n| (n + 10).to_string())
        .unwrap_or_else(|_| f.index.clone());

    let mut body = String::new();
    body.push_str(&floor_open);
    body.push(',');
    body.push_str(&f.base.fangjian);
    body.push(',');
    body.push_str(&p_elev);
    body.push(',');
    body.push_str(&p_door);
    body.push(',');
    body.push_str(&start_field);
    body.push(',');
    body.push_str(&end_time_field(now, minutes));
    body.push(',');
    body.push_str(&index_plus10);
    body.push(',');
    body.push_str(&f.times);
    body.push_str(",N");

    let sign_input = format!(
        "{}{}{}",
        psw.replace(' ', "").to_uppercase(),
        "0000",
        body
    )
    .to_uppercase();
    let mut hasher = md5::Md5::new();
    hasher.update(sign_input.as_bytes());
    let sign = format!("{:x}", hasher.finalize()).to_uppercase();
    let sign16 = sign[0..16].to_string();

    let payload_core = format!("OPEN,{},{}", body, sign16);
    let checksum = new_check_sum(&payload_core);
    Ok(format!("${}*{}\r\n", payload_core.to_uppercase(), checksum))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn decrypts_card_pwd() {
        // Real CardPwd -> "30 8f f3 4e 27 ed"
        let psw = decrypt_card_pwd("FkoxngtR3K8o7PD1no/haWFcgkQFaGQhhv9bXwLek7k=").unwrap();
        assert_eq!(psw, "30 8f f3 4e 27 ed");
    }

    #[test]
    fn matches_real_sample() {
        // Sample captured at 01:24 local, +30min => 01:54 => "2612010154"
        let now = chrono::Local.with_ymd_and_hms(2026, 12, 1, 1, 24, 0).unwrap();
        let f = QrFields {
            card_pwd: "FkoxngtR3K8o7PD1no/haWFcgkQFaGQhhv9bXwLek7k=".into(),
            lcqx: "11".into(),
            ewm_dy: "1".into(),
            ewm_mj: "".into(),
            fangjian: "1001".into(),
            user_id: "1069786".into(),
            call_method: "2".into(),
            minutes: 30,
        };
        let out = build_payload(&f, &now).unwrap();
        assert_eq!(
            out,
            "$OPEN,020004,1001,1,0,0,2612010154,1069786,N,N,859A09A590A66BAC*12\r\n"
        );
    }
}
