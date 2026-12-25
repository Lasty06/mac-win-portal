//! Mac penceresi ve menü çubuğu simgesi (AppKit).
use crate::{platform, state};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::RefCell;
use std::path::PathBuf;

fn tr(t: &'static str, e: &'static str) -> &'static str {
    static TR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *TR.get_or_init(|| NSLocale::preferredLanguages().iter().next().is_some_and(|l| l.to_string().starts_with("tr"))) { t } else { e }
}
fn s(x: &str) -> Retained<NSString> { NSString::from_str(x) }

struct Views {
    win: Retained<NSWindow>, status: Retained<NSTextField>, kick: Retained<NSButton>,
    cap: Retained<NSTextField>, inp: Retained<NSTextField>, cap_b: Retained<NSButton>, inp_b: Retained<NSButton>,
    hist: Retained<NSTextField>, copy: Retained<NSButton>, _item: Retained<NSStatusItem>,
    ver: Retained<NSTextField>, fwd: Retained<NSTextField>, ver_b: Retained<NSButton>,
}
pub struct Ivars { code: String, dir: PathBuf, v: RefCell<Option<Views>>, copied: RefCell<u8> }

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MacWinPortalUi"]
    #[ivars = Ivars]
    pub struct Ui;

    unsafe impl NSObjectProtocol for Ui {}
    unsafe impl NSApplicationDelegate for Ui {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _n: &NSNotification) {
            self.build();
            self.refresh();
        }
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _a: &NSApplication, _v: bool) -> bool { self.show(); true }
    }
    impl Ui {
        #[unsafe(method(tick:))]
        fn tick(&self, _t: &AnyObject) {
            if std::fs::remove_file(self.ivars().dir.join("show")).is_ok() { self.show(); }
            self.refresh();
        }
        #[unsafe(method(open:))]
        fn open(&self, _t: &AnyObject) { self.show(); }
        #[unsafe(method(copyCode:))]
        fn copy_code(&self, _t: &AnyObject) { platform::clip_set(&self.ivars().code); *self.ivars().copied.borrow_mut() = 3; self.refresh(); }
        #[unsafe(method(kick:))]
        fn kick(&self, _t: &AnyObject) { state::kick(); }
        #[unsafe(method(capture:))]
        fn capture(&self, _t: &AnyObject) { settings("Privacy_ScreenCapture"); }
        #[unsafe(method(input:))]
        fn input(&self, _t: &AnyObject) { settings("Privacy_Accessibility"); }
        #[unsafe(method(update:))]
        fn update(&self, _t: &AnyObject) {
            let u = state::upd();
            let ready = u.latest.is_some_and(|l| proto::update::newer(&l, crate::VERSION));
            std::thread::spawn(move || if ready { if crate::update().is_ok() { crate::restart(); } } else { crate::check_update(); });
        }
        #[unsafe(method(renew:))]
        fn renew(&self, _t: &AnyObject) {
            let a = NSAlert::new(self.mtm());
            a.setMessageText(&s(tr("Yeni bağlantı kodu üretilsin mi?", "Create a new connection code?")));
            a.setInformativeText(&s(tr("Eski kod hemen geçersiz olur ve bağlı bilgisayarların bağlantısı kesilir. Diğer bilgisayara yeni kodu girmeniz gerekir.", "The old code stops working immediately and connected computers are disconnected. You will need to enter the new code on the other computer.")));
            a.addButtonWithTitle(&s(tr("Yeni kod üret", "Create new code")));
            a.addButtonWithTitle(&s(tr("Vazgeç", "Cancel")));
            if a.runModal() != NSAlertFirstButtonReturn { return; }
            match crate::load_code(true) {
                Ok(_) => crate::restart(),
                Err(e) => eprintln!("kod yenilenemedi: {e}"),
            }
        }
    }
);

fn settings(p: &str) {
    platform::ask_permissions();
    if let Some(u) = NSURL::URLWithString(&s(&format!("x-apple.systempreferences:com.apple.preference.security?{p}"))) { NSWorkspace::sharedWorkspace().openURL(&u); }
}

impl Ui {
    fn label(&self, t: &str, size: f64, bold: bool, dim: bool) -> Retained<NSTextField> {
        let l = NSTextField::labelWithString(&s(t), self.mtm());
        let f = if bold { NSFont::boldSystemFontOfSize(size) } else { NSFont::systemFontOfSize(size) };
        l.setFont(Some(&f));
        if dim { l.setTextColor(Some(&NSColor::secondaryLabelColor())); }
        l
    }
    fn button(&self, t: &str, a: objc2::runtime::Sel) -> Retained<NSButton> {
        unsafe { NSButton::buttonWithTitle_target_action(&s(t), Some(self), Some(a), self.mtm()) }
    }
    fn stack(&self, v: &[&NSView], vertical: bool, gap: f64) -> Retained<NSStackView> {
        let st = NSStackView::stackViewWithViews(&NSArray::from_slice(v), self.mtm());
        if vertical {
            st.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
            st.setAlignment(NSLayoutAttribute::Leading);
        }
        st.setSpacing(gap);
        st
    }
    fn build(&self) {
        let mtm = self.mtm();
        let app = NSApplication::sharedApplication(mtm);
        // Kopyalama ve pencere kapatma kısayolları için en küçük menü.
        let (bar, item, menu) = (NSMenu::new(mtm), NSMenuItem::new(mtm), NSMenu::new(mtm));
        unsafe {
            menu.addItemWithTitle_action_keyEquivalent(&s(tr("Kopyala", "Copy")), Some(sel!(copy:)), &s("c"));
            menu.addItemWithTitle_action_keyEquivalent(&s(tr("Pencereyi kapat", "Close window")), Some(sel!(performClose:)), &s("w"));
        }
        item.setSubmenu(Some(&menu));
        bar.addItem(&item);
        app.setMainMenu(Some(&bar));

        let title = self.label("MacWin Portal", 20.0, true, false);
        let status = self.label("", 13.0, false, true);
        let kick = self.button(tr("Bağlantıyı kes", "Disconnect"), sel!(kick:));
        let row1 = self.stack(&[&status, &kick], false, 10.0);
        let h_code = self.label(tr("Bağlantı kodu", "Connection code"), 13.0, true, false);
        let code = self.label(&self.ivars().code, 19.0, false, false);
        code.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(19.0, unsafe { NSFontWeightMedium })));
        code.setSelectable(true);
        let copy = self.button(tr("Kodu kopyala", "Copy code"), sel!(copyCode:));
        let renew = self.button(tr("Yeni kod üret…", "Create new code…"), sel!(renew:));
        let row2 = self.stack(&[&copy, &renew], false, 8.0);
        let hint = self.label(tr("Bu kodu Windows'taki MacWin Portal'a girin. Kodu bilen herkes bu Mac'i yönetebilir.", "Enter this code in MacWin Portal on Windows. Anyone with the code can control this Mac."), 12.0, false, true);
        hint.setPreferredMaxLayoutWidth(420.0);
        hint.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
        hint.setMaximumNumberOfLines(0);
        let fwd = self.label("", 12.0, false, true);
        fwd.setSelectable(true);
        let h_perm = self.label(tr("İzinler", "Permissions"), 13.0, true, false);
        let (cap, inp) = (self.label("", 13.0, false, false), self.label("", 13.0, false, false));
        let cap_b = self.button(tr("Ayarları aç", "Open Settings"), sel!(capture:));
        let inp_b = self.button(tr("Ayarları aç", "Open Settings"), sel!(input:));
        let row3 = self.stack(&[&cap, &cap_b], false, 8.0);
        let row4 = self.stack(&[&inp, &inp_b], false, 8.0);
        let h_hist = self.label(tr("Son bağlantılar", "Recent connections"), 13.0, true, false);
        let hist = self.label("", 13.0, false, false);
        hist.setMaximumNumberOfLines(0);
        let ver = self.label("", 12.0, false, true);
        ver.setPreferredMaxLayoutWidth(280.0);
        ver.setMaximumNumberOfLines(3);
        let ver_b = self.button("", sel!(update:));
        let row5 = self.stack(&[&ver, &ver_b], false, 8.0);
        let all = self.stack(&[&title, &row1, &h_code, &code, &row2, &hint, &fwd, &h_perm, &row3, &row4, &h_hist, &hist, &row5], true, 8.0);
        for v in [&*row1 as &NSView, &fwd, &row4, &hist] { all.setCustomSpacing_afterView(20.0, v); }
        all.setEdgeInsets(NSEdgeInsets { top: 20.0, left: 24.0, bottom: 24.0, right: 24.0 });

        let win = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(470.0, 560.0)),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable, NSBackingStoreType::Buffered, false)
        };
        unsafe { win.setReleasedWhenClosed(false) };
        win.setTitle(&s("MacWin Portal"));
        win.setContentView(Some(&all));
        win.center();

        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        if let Some(b) = item.button(mtm) {
            match NSImage::imageWithSystemSymbolName_accessibilityDescription(&s("macbook.and.iphone"), Some(&s("MacWin Portal"))) {
                Some(i) => b.setImage(Some(&i)),
                None => b.setTitle(&s("MWP")),
            }
        }
        let m = NSMenu::new(mtm);
        for (t, a) in [(tr("MacWin Portal'ı aç", "Open MacWin Portal"), sel!(open:)), (tr("Kodu kopyala", "Copy code"), sel!(copyCode:)), (tr("Bağlantıyı kes", "Disconnect"), sel!(kick:))] {
            let i = unsafe { m.addItemWithTitle_action_keyEquivalent(&s(t), Some(a), &s("")) };
            unsafe { i.setTarget(Some(self)) };
        }
        item.setMenu(Some(&m));
        *self.ivars().v.borrow_mut() = Some(Views { win, status, kick, cap, inp, cap_b, inp_b, hist, copy, _item: item, ver, fwd, ver_b });
        unsafe { NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(1.0, self, sel!(tick:), None, true) };
    }
    fn show(&self) {
        self.refresh();
        if let Some(v) = &*self.ivars().v.borrow() {
            #[allow(deprecated)]
            NSApplication::sharedApplication(self.mtm()).activateIgnoringOtherApps(true);
            v.win.makeKeyAndOrderFront(None);
            eprintln!("Pencere açıldı: {}", v.win.isVisible());
        }
    }
    fn refresh(&self) {
        let b = self.ivars().v.borrow();
        let Some(v) = &*b else { return };
        crate::VISIBLE.store(v.win.isVisible(), std::sync::atomic::Ordering::SeqCst);
        let u = state::upd();
        let ready = u.latest.as_ref().is_some_and(|l| proto::update::newer(l, crate::VERSION));
        let what = if u.busy { tr("işlem sürüyor…", "working…").into() }
            else if let Some(e) = &u.error { format!("{}: {}", tr("güncelleme sorunu", "update problem"), e.chars().take(120).collect::<String>()) }
            else if ready { format!("{} {}", u.latest.as_deref().unwrap_or(""), tr("hazır", "available")) }
            else if u.latest.is_some() { tr("güncel", "up to date").into() } else { String::new() };
        v.ver.setStringValue(&s(&format!("{} {}{}{what}", tr("Sürüm", "Version"), crate::VERSION, if what.is_empty() { "" } else { ", " })));
        v.ver_b.setTitle(&s(if ready { tr("Güncelle", "Update") } else { tr("Güncelleme denetle", "Check for updates") }));
        v.ver_b.setEnabled(!u.busy);
        v.fwd.setStringValue(&s(&state::forward_target().map_or(String::new(), |(ip, p)| format!("{}: UDP {p} → {ip}:{p}", tr("Port yönlendirme (isteğe bağlı)", "Port forwarding (optional)")))));
        let (online, h) = state::snapshot();
        let live: Vec<&str> = h.iter().filter(|e| e.live != 0).map(|e| e.name.as_str()).collect();
        v.status.setStringValue(&s(&if !live.is_empty() { format!("{}: {}", tr("Bağlı", "Connected"), live.join(", ")) }
            else { tr(if online { "Çevrimiçi, bağlantı bekleniyor" } else { "İnternete bağlanılıyor…" }, if online { "Online, waiting for a connection" } else { "Going online…" }).into() }));
        v.kick.setHidden(live.is_empty());
        let mut c = self.ivars().copied.borrow_mut();
        v.copy.setTitle(&s(if *c > 0 { tr("Kopyalandı", "Copied") } else { tr("Kodu kopyala", "Copy code") }));
        *c = c.saturating_sub(1);
        let perm = |ok: bool| if ok { tr("verildi", "granted") } else { tr("eksik", "missing") };
        let (cap, inp) = (platform::can_capture(), platform::can_input());
        v.cap.setStringValue(&s(&format!("{}: {}", tr("Ekran Kaydı", "Screen Recording"), perm(cap))));
        v.inp.setStringValue(&s(&format!("{}: {}", tr("Erişilebilirlik (klavye ve fare)", "Accessibility (keyboard and mouse)"), perm(inp))));
        v.cap_b.setHidden(cap);
        v.inp_b.setHidden(inp);
        let f = NSDateFormatter::new();
        f.setDateStyle(NSDateFormatterStyle::MediumStyle);
        f.setTimeStyle(NSDateFormatterStyle::ShortStyle);
        let lines: Vec<String> = h.iter().take(8).map(|e| {
            let d = f.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(e.start as f64)).to_string();
            let m = (if e.live != 0 { state::now() } else { e.end }).saturating_sub(e.start) / 60;
            let how = if e.live != 0 { tr("şu an bağlı", "connected now").to_string() }
                else if m < 1 { tr("1 dakikadan kısa", "under a minute").into() }
                else if m < 60 { format!("{m} {}", tr("dk", "min")) }
                else { format!("{} {} {} {}", m / 60, tr("sa", "h"), m % 60, tr("dk", "min")) };
            format!("{}\n    {d}, {how}", e.name.chars().take(40).collect::<String>())
        }).collect();
        v.hist.setStringValue(&s(&if lines.is_empty() { tr("Henüz kimse bağlanmadı.", "No one has connected yet.").into() } else { lines.join("\n") }));
        if let Some(c) = v.win.contentView() {
            let (mut want, have) = (c.fittingSize(), c.frame().size);
            want.width = want.width.max(470.0);
            if (want.width - have.width).abs() > 1.0 || (want.height - have.height).abs() > 1.0 { v.win.setContentSize(want); }
        }
    }
}

/// Ana iş parçacığında çalışır, dönmez.
pub fn run(code: String, dir: PathBuf) {
    let mtm = MainThreadMarker::new().expect("ana iş parçacığı değil");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let ui = Ui::alloc(mtm).set_ivars(Ivars { code, dir, v: RefCell::new(None), copied: RefCell::new(0) });
    let ui: Retained<Ui> = unsafe { msg_send![super(ui), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*ui)));
    app.run();
}
