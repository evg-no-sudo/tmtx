// SPDX-License-Identifier: GPL-3.0-or-later
//! Native services for the Windows desktop client.
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::{
    Foundation::{ERROR_NOT_FOUND, GetLastError},
    Globalization::GetUserDefaultLocaleName,
    Security::Credentials::*,
    UI::Controls::Dialogs::*,
};
use zeroize::Zeroizing;

pub fn locale() -> Option<String> {
    let mut name = [0u16; 85];
    // SAFETY: name is writable for the supplied number of UTF-16 units.
    let len = unsafe { GetUserDefaultLocaleName(name.as_mut_ptr(), name.len() as i32) };
    (len > 1).then(|| String::from_utf16_lossy(&name[..len as usize - 1]))
}

pub fn credentials(
    slot: crate::profile::Slot,
    action: &str,
    input: Option<&str>,
    mut cancelled: impl FnMut() -> bool,
) -> Result<Option<Zeroizing<String>>, &'static str> {
    let fail = gettext!("Не удалось открыть сохранённый профиль.");
    if cancelled() {
        return Err(fail);
    }
    #[cfg(not(test))]
    let target = "TMTX/Matrix/v1";
    #[cfg(test)]
    let target = format!("TMTX/Test/{}/v1", std::process::id());
    let target = if slot == crate::profile::Slot::default() {
        target.to_string()
    } else {
        format!("{target}/{}", slot.name())
    };
    let mut name: Vec<_> = target.encode_utf16().chain([0]).collect();
    // SAFETY: the target name is NUL terminated. Credential Manager copies the
    // input synchronously. Read results are copied before releasing the record.
    unsafe {
        match action {
            "lookup" => {
                let mut record = std::ptr::null_mut();
                if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut record) == 0 {
                    return if GetLastError() == ERROR_NOT_FOUND {
                        Ok(None)
                    } else {
                        Err(fail)
                    };
                }
                let blob = (*record).CredentialBlob;
                let len = (*record).CredentialBlobSize as usize;
                let text = if !blob.is_null()
                    && len > 0
                    && len <= CRED_MAX_CREDENTIAL_BLOB_SIZE as usize
                {
                    std::str::from_utf8(std::slice::from_raw_parts(blob, len))
                        .ok()
                        .map(|s| Zeroizing::new(s.to_owned()))
                } else {
                    None
                };
                CredFree(record.cast());
                return text.map(Some).ok_or(fail);
            }
            "store" => {
                let bytes = input.ok_or(fail)?.as_bytes();
                if bytes.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
                    return Err(fail);
                }
                let record = CREDENTIALW {
                    Type: CRED_TYPE_GENERIC,
                    TargetName: name.as_mut_ptr(),
                    Persist: CRED_PERSIST_LOCAL_MACHINE,
                    CredentialBlobSize: bytes.len() as u32,
                    CredentialBlob: bytes.as_ptr().cast_mut(),
                    ..Default::default()
                };
                if CredWriteW(&record, 0) == 0 {
                    return Err(fail);
                }
            }
            "clear" => {
                if CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) == 0
                    && GetLastError() != ERROR_NOT_FOUND
                {
                    return Err(fail);
                }
            }
            _ => return Err(fail),
        }
    }
    Ok(Some(Zeroizing::new(String::new())))
}

pub fn choose(save: bool) -> Option<PathBuf> {
    select(save, false, false)?.into_iter().next()
}
pub fn attachments(media: bool) -> Option<Vec<PathBuf>> {
    select(false, media, true)
}
fn select(save: bool, media: bool, multiple: bool) -> Option<Vec<PathBuf>> {
    let mut file = vec![0u16; 32768];
    if save {
        for (dst, src) in file.iter_mut().zip("TMTX-keys.txt".encode_utf16()) {
            *dst = src;
        }
    }
    let filter: Vec<_> = if media {
        format!(
            "{}\0*.jpg;*.jpeg;*.png;*.gif;*.webp;*.mp4;*.mov;*.webm;*.mkv\0\0",
            gettext!("Фото или видео")
        )
    } else {
        format!("{}\0*.*\0\0", gettext!("Файл"))
    }
    .encode_utf16()
    .collect();
    let mut options = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | if multiple { OFN_ALLOWMULTISELECT } else { 0 }
            | OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    // SAFETY: both UTF-16 buffers stay alive for the synchronous dialog.
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut options)
        } else {
            GetOpenFileNameW(&mut options)
        }
    };
    if ok == 0 {
        return None;
    }
    selection(&file, multiple)
}

fn selection(file: &[u16], multiple: bool) -> Option<Vec<PathBuf>> {
    let mut parts = file
        .split(|&v| v == 0)
        .take_while(|s| !s.is_empty())
        .map(OsString::from_wide);
    let first = PathBuf::from(parts.next()?);
    if multiple {
        let files: Vec<_> = parts.map(|name| first.join(name)).collect();
        if !files.is_empty() {
            return Some(files);
        }
    }
    Some(vec![first])
}

#[test]
fn single_and_multiple_files() {
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let a = PathBuf::from("C:/tmp/файл 1.png");
    assert_eq!(
        selection(&wide("C:/tmp/файл 1.png\0\0"), true),
        Some(vec![a.clone()])
    );
    assert_eq!(
        selection(&wide("C:/tmp\0файл 1.png\0b.txt\0\0"), true),
        Some(vec![a, "C:/tmp/b.txt".into()])
    );
}
