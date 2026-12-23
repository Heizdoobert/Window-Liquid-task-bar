//! UI Automation: what screen readers and other assistive programs see of the dock and its
//! pop-ups. `view.rs` publishes each window's elements when it draws them; the providers answer
//! from that copy, on whatever thread UI Automation asks, and never touch the app. What they are
//! asked to do is posted to the window (`WM_UIA`), so a caller never waits for the dock.

use crate::draw::Rect;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Variant::{VARENUM, VT_BOOL, VT_BSTR, VT_EMPTY, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{BSTR, Error, HRESULT, IUnknown, IUnknown_Vtbl, Interface, Result, implement, interface};

/// WM_APP + 44, posted to the window an element is in: wparam is the element's id, lparam what
/// to do (`INVOKE`, `FOCUS`).
pub const WM_UIA: u32 = 0x8000 + 44;
pub const INVOKE: isize = 0;
pub const FOCUS: isize = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Button,
    MenuItem,
    ListItem,
}

/// One thing in a window that can be pressed.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// The same for the same thing from one draw to the next (`id_of`).
    pub id: i32,
    /// With its state: "Firefox, 3 windows, active".
    pub name: String,
    /// The state alone.
    pub status: String,
    pub role: Role,
    /// On the screen, in pixels.
    pub rect: Rect,
    pub focused: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Window {
    name: String,
    elements: Vec<Element>,
}

static WINDOWS: Mutex<BTreeMap<isize, Arc<Window>>> = Mutex::new(BTreeMap::new());

fn windows() -> MutexGuard<'static, BTreeMap<isize, Arc<Window>>> {
    WINDOWS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn window(hwnd: isize) -> Arc<Window> {
    windows().get(&hwnd).cloned().unwrap_or_default()
}

/// An element's id from what it stands for (FNV-1a; never negative).
pub fn id_of(key: &str) -> i32 {
    let h = key.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    (h & 0x7fff_ffff) as i32
}

/// Keeps what a window shows now, and tells listening programs what changed.
pub fn publish(hwnd: HWND, name: &str, elements: Vec<Element>) {
    let h = hwnd.0 as isize;
    let now = Arc::new(Window { name: name.to_owned(), elements });
    let was = windows().insert(h, now.clone()).unwrap_or_default();
    // SAFETY: asks whether anyone listens; no arguments.
    if *was == *now || !unsafe { UiaClientsAreListening() }.as_bool() {
        return;
    }
    if !was.elements.iter().map(|e| e.id).eq(now.elements.iter().map(|e| e.id))
        && let Ok(root) = simple(Root { hwnd: h })
    {
        // SAFETY: our own provider; no runtime id is passed for this kind of change.
        let _ = unsafe { UiaRaiseStructureChangedEvent(&root, StructureChangeType_ChildrenInvalidated, std::ptr::null_mut(), 0) };
    }
    for e in &now.elements {
        let old = was.elements.iter().find(|o| o.id == e.id);
        let renamed = old.filter(|o| o.name != e.name);
        let focused = e.focused && !old.is_some_and(|o| o.focused);
        if renamed.is_none() && !focused {
            continue;
        }
        let Ok(p) = simple(Child { hwnd: h, id: e.id }) else { continue };
        // SAFETY: our own provider, and values that outlive the calls.
        unsafe {
            if let Some(o) = renamed {
                windows::core::link!("uiautomationcore.dll" "system" fn UiaRaiseAutomationPropertyChangedEvent(provider: *mut std::ffi::c_void, id: UIA_PROPERTY_ID, old: Value, new: Value) -> HRESULT);
                // (The call only reads the texts: they are freed here, after it.)
                let (old, new) = (BSTR::from(o.name.as_str()), BSTR::from(e.name.as_str()));
                let _ = UiaRaiseAutomationPropertyChangedEvent(p.as_raw(), UIA_NamePropertyId, Value::new(VT_BSTR, old.as_ptr() as u64), Value::new(VT_BSTR, new.as_ptr() as u64));
            }
            if focused {
                let _ = UiaRaiseAutomationEvent(&p, UIA_AutomationFocusChangedEventId);
            }
        }
    }
}

/// Answers `WM_GETOBJECT`; None when it asks for something else, or a window that published
/// nothing (the default handling's).
/// Call it before the app is borrowed: it can come while the app is busy.
pub fn get_object(hwnd: HWND, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    // The object id is the low 32 bits.
    if l.0 as i32 != UiaRootObjectId || !windows().contains_key(&(hwnd.0 as isize)) {
        return None;
    }
    let root = simple(Root { hwnd: hwnd.0 as isize }).ok()?;
    // SAFETY: hands our own provider to UI Automation for the message it asked with.
    Some(unsafe { UiaReturnRawElementProvider(hwnd, w, l, &root) })
}

/// A window is going (`WM_DESTROY`): UI Automation lets go of its providers.
pub fn gone(hwnd: HWND) {
    if windows().remove(&(hwnd.0 as isize)).is_none() {
        return;
    }
    // SAFETY: the documented way to release a window's providers.
    unsafe { UiaReturnRawElementProvider(hwnd, WPARAM(0), LPARAM(0), None::<&IRawElementProviderSimple>) };
}

// ---------- Providers ----------

// The windows crate has `VARIANT`, and lets `IRawElementProviderSimple` be implemented, only with
// its `Win32_System_Ole` feature on. Until Cargo.toml has it, the little needed is declared here.

/// A `VARIANT` (64-bit): what it holds, then the value.
#[repr(C)]
struct Value {
    vt: VARENUM,
    reserved: [u16; 3],
    value: u64,
    more: u64,
}

impl Value {
    fn new(vt: VARENUM, value: u64) -> Value {
        Value { vt, reserved: [0; 3], value, more: 0 }
    }
    /// The text belongs to whoever gets the value.
    fn text(t: &str) -> Value {
        Value::new(VT_BSTR, BSTR::from(t).into_raw() as u64)
    }
    fn number(n: i32) -> Value {
        Value::new(VT_I4, n as u32 as u64)
    }
    fn yes(b: bool) -> Value {
        Value::new(VT_BOOL, if b { 0xffff } else { 0 })
    }
    fn nothing() -> Value {
        Value::new(VT_EMPTY, 0)
    }
}

#[interface("d6dd68d1-86fd-4332-8666-9abedea2d24c")]
unsafe trait ISimple: IUnknown {
    fn provider_options(&self, out: *mut ProviderOptions) -> HRESULT;
    fn get_pattern_provider(&self, pattern: UIA_PATTERN_ID, out: *mut *mut std::ffi::c_void) -> HRESULT;
    fn get_property_value(&self, property: UIA_PROPERTY_ID, out: *mut Value) -> HRESULT;
    fn host_raw_element_provider(&self, out: *mut *mut std::ffi::c_void) -> HRESULT;
}

fn simple(p: impl Into<ISimple>) -> Result<IRawElementProviderSimple> {
    p.into().cast()
}

/// A window: the parent of all its elements.
#[implement(ISimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root {
    hwnd: isize,
}

#[implement(ISimple, IRawElementProviderFragment, IInvokeProvider)]
struct Child {
    hwnd: isize,
    id: i32,
}

/// The element was there and is not any more.
fn unavailable() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}

/// Nothing there: success, with no object.
fn none<T>() -> Result<T> {
    Err(Error::empty())
}

fn child(hwnd: isize, e: Option<&Element>) -> Result<IRawElementProviderFragment> {
    e.map_or_else(none, |e| Ok(Child { hwnd, id: e.id }.into()))
}

fn post(hwnd: isize, id: i32, what: isize) -> Result<()> {
    // SAFETY: a posted message to our own window, with plain numbers.
    unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), WM_UIA, WPARAM(id as usize), LPARAM(what)) }
}

/// A runtime id: "within the window's own", then the element's.
fn runtime_id(id: i32) -> Result<*mut SAFEARRAY> {
    windows::core::link!("oleaut32.dll" "system" fn SafeArrayCreateVector(vt: VARENUM, llbound: i32, celements: u32) -> *mut SAFEARRAY);
    windows::core::link!("oleaut32.dll" "system" fn SafeArrayPutElement(psa: *const SAFEARRAY, rgindices: *const i32, pv: *const std::ffi::c_void) -> HRESULT);
    // SAFETY: a new array of two i32s, filled within its bounds; the caller frees it.
    unsafe {
        let a = SafeArrayCreateVector(VT_I4, 0, 2);
        if a.is_null() {
            return Err(Error::from_hresult(E_OUTOFMEMORY));
        }
        for (i, v) in [UiaAppendRuntimeId as i32, id].into_iter().enumerate() {
            SafeArrayPutElement(a, &(i as i32), std::ptr::from_ref(&v).cast()).ok()?;
        }
        Ok(a)
    }
}

impl ISimple_Impl for Root_Impl {
    unsafe fn provider_options(&self, out: *mut ProviderOptions) -> HRESULT {
        // SAFETY: UI Automation passes a place for the answer.
        unsafe { out.write(ProviderOptions_ServerSideProvider) };
        S_OK
    }
    unsafe fn get_pattern_provider(&self, _pattern: UIA_PATTERN_ID, out: *mut *mut std::ffi::c_void) -> HRESULT {
        // SAFETY: as above.
        unsafe { out.write(std::ptr::null_mut()) };
        S_OK
    }
    #[allow(non_upper_case_globals)]
    unsafe fn get_property_value(&self, property: UIA_PROPERTY_ID, out: *mut Value) -> HRESULT {
        let v = match property {
            UIA_NamePropertyId => Value::text(window(self.hwnd).name.as_str()),
            UIA_ControlTypePropertyId => Value::number(UIA_ToolBarControlTypeId.0),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => Value::yes(true),
            _ => Value::nothing(),
        };
        // SAFETY: as above (what the place held is not ours to free).
        unsafe { out.write(v) };
        S_OK
    }
    unsafe fn host_raw_element_provider(&self, out: *mut *mut std::ffi::c_void) -> HRESULT {
        // SAFETY: as above; the reference is handed to the caller.
        unsafe {
            match UiaHostProviderFromHwnd(HWND(self.hwnd as *mut _)) {
                Ok(p) => {
                    out.write(p.into_raw());
                    S_OK
                }
                Err(e) => {
                    out.write(std::ptr::null_mut());
                    e.code()
                }
            }
        }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    #[allow(non_upper_case_globals)]
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let w = window(self.hwnd);
        match direction {
            NavigateDirection_FirstChild => child(self.hwnd, w.elements.first()),
            NavigateDirection_LastChild => child(self.hwnd, w.elements.last()),
            // The window itself answers for its parent and siblings.
            _ => none(),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(UiaRect::default())
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { hwnd: self.hwnd }.into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let (x, y) = (x as f32, y as f32);
        let w = window(self.hwnd);
        child(self.hwnd, w.elements.iter().find(|e| x >= e.rect.x && x < e.rect.right() && y >= e.rect.y && y < e.rect.bottom()))
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        child(self.hwnd, window(self.hwnd).elements.iter().find(|e| e.focused))
    }
}

impl Child {
    fn element(&self) -> Result<Element> {
        window(self.hwnd).elements.iter().find(|e| e.id == self.id).cloned().ok_or_else(unavailable)
    }
}

impl ISimple_Impl for Child_Impl {
    unsafe fn provider_options(&self, out: *mut ProviderOptions) -> HRESULT {
        // SAFETY: UI Automation passes a place for the answer.
        unsafe { out.write(ProviderOptions_ServerSideProvider) };
        S_OK
    }
    unsafe fn get_pattern_provider(&self, pattern: UIA_PATTERN_ID, out: *mut *mut std::ffi::c_void) -> HRESULT {
        let p = if pattern == UIA_InvokePatternId { IInvokeProvider::from(Child { hwnd: self.hwnd, id: self.id }).into_raw() } else { std::ptr::null_mut() };
        // SAFETY: as above; the reference is handed to the caller.
        unsafe { out.write(p) };
        S_OK
    }
    #[allow(non_upper_case_globals)]
    unsafe fn get_property_value(&self, property: UIA_PROPERTY_ID, out: *mut Value) -> HRESULT {
        let (v, hr) = match self.element() {
            Err(e) => (Value::nothing(), e.code()),
            Ok(e) => {
                let v = match property {
                    UIA_NamePropertyId => Value::text(e.name.as_str()),
                    UIA_ItemStatusPropertyId => Value::text(e.status.as_str()),
                    UIA_AutomationIdPropertyId => Value::text(e.id.to_string().as_str()),
                    UIA_ControlTypePropertyId => Value::number(match e.role {
                        Role::Button => UIA_ButtonControlTypeId.0,
                        Role::MenuItem => UIA_MenuItemControlTypeId.0,
                        Role::ListItem => UIA_ListItemControlTypeId.0,
                    }),
                    UIA_HasKeyboardFocusPropertyId => Value::yes(e.focused),
                    UIA_IsKeyboardFocusablePropertyId | UIA_IsEnabledPropertyId | UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => Value::yes(true),
                    _ => Value::nothing(),
                };
                (v, S_OK)
            }
        };
        // SAFETY: as above (what the place held is not ours to free).
        unsafe { out.write(v) };
        hr
    }
    unsafe fn host_raw_element_provider(&self, out: *mut *mut std::ffi::c_void) -> HRESULT {
        // SAFETY: as above.
        unsafe { out.write(std::ptr::null_mut()) };
        S_OK
    }
}

impl IRawElementProviderFragment_Impl for Child_Impl {
    #[allow(non_upper_case_globals)]
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if direction == NavigateDirection_Parent {
            return Ok(Root { hwnd: self.hwnd }.into());
        }
        let w = window(self.hwnd);
        let at = w.elements.iter().position(|e| e.id == self.id).ok_or_else(unavailable)?;
        match direction {
            NavigateDirection_NextSibling => child(self.hwnd, w.elements.get(at + 1)),
            NavigateDirection_PreviousSibling => child(self.hwnd, at.checked_sub(1).and_then(|a| w.elements.get(a))),
            _ => none(),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        runtime_id(self.id)
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let r = self.element()?.rect;
        Ok(UiaRect { left: r.x as f64, top: r.y as f64, width: r.w as f64, height: r.h as f64 })
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        self.element()?;
        post(self.hwnd, self.id, FOCUS)
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { hwnd: self.hwnd }.into())
    }
}

impl IInvokeProvider_Impl for Child_Impl {
    fn Invoke(&self) -> Result<()> {
        self.element()?;
        post(self.hwnd, self.id, INVOKE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walks a published window as a screen reader does. Needs Windows' (or Wine's) COM.
    #[test]
    fn a_reader_sees_what_was_published() {
        let e = |key: &str, x: f32, focused| Element { id: id_of(key), name: key.into(), status: "active".into(), role: Role::Button, rect: Rect::new(x, 0.0, 40.0, 40.0), focused };
        windows().insert(7, Arc::new(Window { name: "Taskbar".into(), elements: vec![e("a", 0.0, false), e("b", 44.0, true)] }));
        let root: IRawElementProviderFragmentRoot = Root { hwnd: 7 }.into();
        let f: IRawElementProviderFragment = root.cast().unwrap();
        // SAFETY: calls on our own live providers.
        unsafe {
            let name = |f: &IRawElementProviderFragment| {
                let mut v = Value::nothing();
                f.cast::<ISimple>().unwrap().get_property_value(UIA_NamePropertyId, &mut v).unwrap();
                assert_eq!(v.vt, VT_BSTR);
                BSTR::from_raw(v.value as *const u16).to_string()
            };
            assert_eq!(name(&f), "Taskbar");
            let a = f.Navigate(NavigateDirection_FirstChild).unwrap();
            let b = a.Navigate(NavigateDirection_NextSibling).unwrap();
            assert_eq!((name(&a), name(&b)), ("a".into(), "b".into()));
            assert!(b.Navigate(NavigateDirection_NextSibling).is_err());
            assert_eq!(name(&b.Navigate(NavigateDirection_Parent).unwrap()), "Taskbar");
            assert_eq!(name(&root.GetFocus().unwrap()), "b");
            assert_eq!(name(&root.ElementProviderFromPoint(10.0, 10.0).unwrap()), "a");
            assert!(root.ElementProviderFromPoint(42.0, 10.0).is_err());
            assert_eq!(b.BoundingRectangle().unwrap().left, 44.0);
            let s: IRawElementProviderSimple = b.cast().unwrap();
            assert!(s.GetPatternProvider(UIA_InvokePatternId).unwrap().cast::<IInvokeProvider>().is_ok());
            assert!(s.GetPatternProvider(UIA_TogglePatternId).is_err());
            assert!(!b.GetRuntimeId().unwrap().is_null());
            // Gone from the dock: every question about it says so.
            windows().remove(&7);
            assert_eq!(b.BoundingRectangle().unwrap_err().code().0 as u32, UIA_E_ELEMENTNOTAVAILABLE);
        }
    }

    /// Questions come on UI Automation's own threads while the dock draws or goes away: none may
    /// wait for it or fail with a panic.
    #[test]
    fn questions_while_the_window_changes() {
        let e = |key: &str| Element { id: id_of(key), name: key.into(), status: String::new(), role: Role::Button, rect: Rect::default(), focused: false };
        let hwnd = HWND(8 as *mut _);
        let asking = std::thread::spawn(|| {
            for _ in 0..2000 {
                let root = IRawElementProviderFragment::from(Root { hwnd: 8 });
                // SAFETY: calls on our own live providers.
                unsafe {
                    if let Ok(a) = root.Navigate(NavigateDirection_FirstChild) {
                        let _ = (a.BoundingRectangle(), a.Navigate(NavigateDirection_NextSibling));
                    }
                }
            }
        });
        for n in 0..500 {
            publish(hwnd, "Taskbar", if n % 2 == 0 { vec![e("a"), e("b")] } else { vec![e("b")] });
            windows().remove(&8);
        }
        asking.join().unwrap();
        // A window that published nothing is the default handling's.
        assert!(get_object(hwnd, WPARAM(0), LPARAM(UiaRootObjectId as isize)).is_none());
    }
}
