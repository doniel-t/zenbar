//! Readings of Japanese text (kanji → hiragana, split into words) from the
//! Microsoft Japanese IME's morphological analyzer (`IFELanguage`), which
//! ships with Windows' Japanese language support. Used to show romaji under
//! translations in the launcher.
//!
//! COM, single-threaded: call from a thread initialized as STA.

use windows::Win32::System::Com::{CLSCTX_ALL, CLSIDFromProgID, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Input::Ime::{FELANG_CMODE_HIRAGANAOUT, FELANG_CMODE_NOINVISIBLECHAR, FELANG_CMODE_PRECONV, FELANG_REQ_REV, IFELanguage, MORRSLT};
use windows::core::{PCWSTR, w};

/// The words of `text` with their hiragana readings: `今日は良い天気` →
/// [("今日", "きょう"), ("は", "は"), …]. `None` without the Japanese IME.
pub fn words(text: &str) -> Option<Vec<(String, String)>> {
    unsafe {
        let clsid = CLSIDFromProgID(w!("MSIME.Japan")).ok()?;
        let ime: IFELanguage = CoCreateInstance(&clsid, None, CLSCTX_ALL).ok()?;
        ime.Open().ok()?;
        let input: Vec<u16> = text.encode_utf16().collect();
        let mut info = 0u32;
        let mut res: *mut MORRSLT = std::ptr::null_mut();
        let ok = ime
            .GetJMorphResult(
                FELANG_REQ_REV,
                FELANG_CMODE_HIRAGANAOUT | FELANG_CMODE_NOINVISIBLECHAR | FELANG_CMODE_PRECONV,
                input.len() as i32,
                PCWSTR(input.as_ptr()),
                &mut info,
                &mut res,
            )
            .is_ok();
        let out = (ok && !res.is_null()).then(|| {
            let r = &*res;
            let output = std::slice::from_raw_parts(r.pwchOutput.0, r.cchOutput as usize);
            let wdd = std::slice::from_raw_parts(r.pWDD, r.cWDD.max(0) as usize);
            wdd.iter()
                .filter_map(|d| {
                    // reverse conversion: "disp" is the reading we asked for,
                    // "read" the matching part of the input
                    let reading = output.get(d.wDispPos as usize..(d.wDispPos + d.cchDisp) as usize)?;
                    let (pos, len) = (d.Anonymous1.wReadPos as usize, d.Anonymous2.cchRead as usize);
                    let word = input.get(pos..pos + len)?;
                    Some((String::from_utf16_lossy(word), String::from_utf16_lossy(reading)))
                })
                .filter(|(w, r)| !w.is_empty() || !r.is_empty())
                .collect::<Vec<_>>()
        });
        if !res.is_null() {
            CoTaskMemFree(Some(res as *const _));
        }
        let _ = ime.Close();
        out
    }
}

#[cfg(test)]
mod tests {
    /// Needs the Japanese IME: `cargo test --release --bin caelum jreading -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn jreading_probe() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        for t in ["今日はいい天気ですね", "今日は良い天気ですね", "お元気ですか？", "日本語を勉強しています。", "コーヒーを飲みたい"] {
            println!("{t}: {:?}", super::words(t));
        }
    }
}
