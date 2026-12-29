//! Files come from Spotlight, which already knows the names of all of them.

use std::ffi::c_void;
use std::path::Path;
use std::sync::Mutex;

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::string::{CFString, CFStringRef};

/// The core picks the best of these. A short query fits thousands.
const MOST: isize = 300;

/// One query at a time, because they are not made for more.
static SPOTLIGHT: Mutex<()> = Mutex::new(());

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    static kMDItemPath: CFStringRef;
    fn MDQueryCreate(allocator: *const c_void, query: CFStringRef, values: CFArrayRef, order: CFArrayRef) -> CFTypeRef;
    fn MDQuerySetSortOptionFlagsForAttribute(query: CFTypeRef, name: CFStringRef, options: u32) -> u8;
    fn MDQuerySetMaxCount(query: CFTypeRef, most: isize);
    fn MDQueryExecute(query: CFTypeRef, options: usize) -> u8;
    fn MDQueryGetResultCount(query: CFTypeRef) -> isize;
    fn MDQueryGetResultAtIndex(query: CFTypeRef, index: isize) -> CFTypeRef;
    fn MDItemCopyAttribute(item: CFTypeRef, name: CFStringRef) -> CFTypeRef;
}

/// The paths with a name that fits, one on each line, where folders end with a separator. The newest come first.
pub fn find(query: &str) -> String {
    /// `kMDQueryReverseSortOrderFlag`
    const NEWEST_FIRST: u32 = 1;
    /// `kMDQuerySynchronous`
    const WAIT: usize = 1;
    let Some(expression) = expression(query) else { return String::new() };
    let _alone = SPOTLIGHT.lock().unwrap_or_else(|error| error.into_inner());
    let (expression, changed) = (CFString::new(&expression), CFString::new("kMDItemFSContentChangeDate"));
    let order = CFArray::from_CFTypes(std::slice::from_ref(&changed));
    let mut list = String::new();
    // SAFETY: only this thread has the query, everything passed in outlives its call, and an item belongs to the query.
    unsafe {
        let query = MDQueryCreate(std::ptr::null(), expression.as_concrete_TypeRef(), std::ptr::null(), order.as_concrete_TypeRef());
        if query.is_null() {
            return list;
        }
        let query = CFType::wrap_under_create_rule(query);
        let query = query.as_CFTypeRef();
        MDQuerySetSortOptionFlagsForAttribute(query, changed.as_concrete_TypeRef(), NEWEST_FIRST);
        MDQuerySetMaxCount(query, MOST);
        if MDQueryExecute(query, WAIT) != 0 {
            for index in 0..MDQueryGetResultCount(query) {
                let Some(path) = path_of(MDQueryGetResultAtIndex(query, index)) else { continue };
                // Spotlight can still know a file that is gone.
                let Ok(info) = Path::new(&path).metadata() else { continue };
                list.push_str(&path);
                if info.is_dir() {
                    list.push('/');
                }
                list.push('\n');
            }
        }
    }
    list
}

/// # Safety
/// The item has to belong to a query that is still there.
unsafe fn path_of(item: CFTypeRef) -> Option<String> {
    // SAFETY: the name outlives the call, and what is copied belongs to the caller.
    let path = unsafe {
        let path = MDItemCopyAttribute(item, kMDItemPath);
        (!path.is_null()).then(|| CFType::wrap_under_create_rule(path))
    };
    let path = path?.downcast_into::<CFString>()?.to_string();
    (!path.contains(['\t', '\n', '\r'])).then_some(path)
}

/// Every typed word has to start a word of the name. With `w` Spotlight finds those in its index, also behind a dash. A
/// `*` in front would make it read every name there is. The apps are in the list already.
fn expression(query: &str) -> Option<String> {
    let mut parts: Vec<String> = query.split_whitespace().map(|word| format!("kMDItemFSName == \"{}*\"cdw", escape(word))).collect();
    if parts.is_empty() {
        return None;
    }
    parts.push("kMDItemContentType != \"com.apple.application-bundle\"".to_owned());
    Some(parts.join(" && "))
}

fn escape(word: &str) -> String {
    word.replace('\\', "\\\\").replace('"', "\\\"").replace('*', "\\*").replace('?', "\\?")
}

/// Spotlight needs no extra program.
pub fn start() -> Result<(), String> {
    Ok(())
}

/// Disk maps stay with blood-tree, which this first Mac version does not ship.
pub fn show(_folder: Option<&Path>) -> Result<(), String> {
    Err("Disk maps are not on the Mac yet".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_is_asked_for_and_none_can_break_out() {
        let expected = r#"kMDItemFSName == "tax*"cdw && kMDItemFSName == "a\"b\*c*"cdw && kMDItemContentType != "com.apple.application-bundle""#;
        assert_eq!(expression(r#" tax a"b*c "#).unwrap(), expected);
        assert!(expression("  ").is_none());
    }

    #[test]
    fn what_is_found_is_there_and_folders_end_with_a_separator() {
        // An index is not everywhere, so this can be empty.
        for line in find("library").lines() {
            assert!(Path::new(line).is_dir() == line.ends_with('/'), "{line}");
        }
    }
}
