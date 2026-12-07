/// Windows protects the island's own optional custom-query settings under the signed-in user.
#[cfg(windows)]
pub(super) fn protect(raw: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(raw.len()).map_err(|_| "设置内容过大")?,
        pbData: raw.as_ptr().cast_mut(),
    };
    let mut owned = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        let result = if encrypt {
            CryptProtectData(&input, None, None, None, None, flags, &mut owned)
        } else {
            CryptUnprotectData(&input, None, None, None, None, flags, &mut owned)
        };
        result.map_err(|_| crate::tr!("无法访问本机已保存的设置", "Cannot access local protected settings").to_owned())?;
        let bytes = if owned.cbData == 0 { Vec::new() } else {
            if owned.pbData.is_null() { return Err("Windows 返回了无效的设置数据".into()); }
            std::slice::from_raw_parts(owned.pbData, owned.cbData as usize).to_vec()
        };
        if !owned.pbData.is_null() { LocalFree(HLOCAL(owned.pbData.cast())); }
        Ok(bytes)
    }
}

#[cfg(not(windows))]
pub(super) fn protect(_: &[u8], _: bool) -> Result<Vec<u8>, String> {
    Err("当前平台无法使用 Windows 用户数据保护".into())
}
