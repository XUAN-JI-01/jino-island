//! The system SQLite library provides read-only metadata for opted-in Windows integrations.
use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    path::Path,
    ptr,
};

#[link(name = "winsqlite3", kind = "raw-dylib")]
extern "C" {
    pub(crate) fn sqlite3_open_v2(
        file: *const c_char,
        db: *mut *mut c_void,
        flags: c_int,
        vfs: *const c_char,
    ) -> c_int;
    pub(crate) fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        bytes: c_int,
        stmt: *mut *mut c_void,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
    fn sqlite3_bind_int64(stmt: *mut c_void, index: c_int, value: i64) -> c_int;
    fn sqlite3_step(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_count(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_text(stmt: *mut c_void, index: c_int) -> *const u8;
    fn sqlite3_column_bytes(stmt: *mut c_void, index: c_int) -> c_int;
    #[cfg(test)]
    pub(crate) fn sqlite3_exec(
        db: *mut c_void,
        sql: *const c_char,
        callback: Option<
            unsafe extern "C" fn(*mut c_void, c_int, *mut *mut c_char, *mut *mut c_char) -> c_int,
        >,
        context: *mut c_void,
        error: *mut *mut c_char,
    ) -> c_int;
}
struct Database(*mut c_void);
struct Statement(*mut c_void);
impl Drop for Database {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                sqlite3_close(self.0);
            }
        }
    }
}
impl Drop for Statement {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                sqlite3_finalize(self.0);
            }
        }
    }
}

pub(crate) fn rows<const N: usize>(
    path: &Path,
    sql: &CStr,
    values: &[i64],
) -> Option<Vec<[String; N]>> {
    if !path.is_file() {
        return Some(Vec::new());
    }
    let filename = CString::new(path.to_str()?).ok()?;
    let mut db = Database(ptr::null_mut());
    // SQLITE_OPEN_READONLY never creates a missing database. Each guard owns exactly one C handle.
    if unsafe { sqlite3_open_v2(filename.as_ptr(), &mut db.0, 1, ptr::null()) } != 0 {
        return None;
    }
    let mut statement = Statement(ptr::null_mut());
    if unsafe { sqlite3_prepare_v2(db.0, sql.as_ptr(), -1, &mut statement.0, ptr::null_mut()) } != 0
        || statement.0.is_null()
    {
        return None;
    }
    if unsafe { sqlite3_column_count(statement.0) } != N as c_int {
        return None;
    }
    for (index, value) in values.iter().enumerate() {
        if unsafe { sqlite3_bind_int64(statement.0, index as c_int + 1, *value) } != 0 {
            return None;
        }
    }
    let mut rows = Vec::new();
    loop {
        match unsafe { sqlite3_step(statement.0) } {
            100 => rows.push(std::array::from_fn(|index| {
                // SQLite keeps the column slice valid until this statement advances or is finalized.
                let raw = unsafe { sqlite3_column_text(statement.0, index as c_int) };
                if raw.is_null() {
                    String::new()
                } else {
                    let n = unsafe { sqlite3_column_bytes(statement.0, index as c_int) }.max(0)
                        as usize;
                    String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(raw, n) })
                        .into_owned()
                }
            })),
            101 => return Some(rows),
            _ => return None,
        }
    }
}
