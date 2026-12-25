//! macOS: ekran yakalama (ScreenCaptureKit), donanım H.264 (VideoToolbox), klavye/fare, pano.
use crate::video::{avcc_to_annexb, Sink};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_core_foundation::*;
use objc2_core_graphics::*;
use objc2_core_media::*;
use objc2_core_video::{kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, CVImageBuffer};
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol, NSString};
use objc2_screen_capture_kit::*;
use objc2_video_toolbox::*;
use proto::{Display, Mods};
use std::ffi::c_void;
use std::process::{Child, Command};
use std::ptr::{null, null_mut, NonNull};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// Bu nesneler iş parçacıkları arasında yalnızca Mutex ile veya tek sahipli taşınır.
struct Shared<T>(T);
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

pub fn can_capture() -> bool { CGPreflightScreenCaptureAccess() }
pub fn can_input() -> bool { unsafe { objc2_application_services::AXIsProcessTrusted() } }
pub fn ask_permissions() {
    if !can_capture() { CGRequestScreenCaptureAccess(); }
    if !can_input() {
        unsafe {
            let k = objc2_application_services::kAXTrustedCheckOptionPrompt;
            let d = CFDictionary::from_slices(&[k], &[kCFBooleanTrue.unwrap()]);
            objc2_application_services::AXIsProcessTrustedWithOptions(Some(d.as_opaque()));
        }
    }
}

fn pixels(id: u32) -> (u32, u32) {
    let m = CGDisplayCopyDisplayMode(id);
    match m.as_deref() {
        Some(m) => (CGDisplayMode::pixel_width(Some(m)) as u32, CGDisplayMode::pixel_height(Some(m)) as u32),
        None => { let b = CGDisplayBounds(id); (b.size.width as u32, b.size.height as u32) }
    }
}
pub fn displays() -> Vec<Display> {
    let (mut ids, mut n) = ([0u32; 16], 0u32);
    unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) };
    let main = CGMainDisplayID();
    ids[..n as usize].iter().map(|&id| { let (w, h) = pixels(id); Display { id, w, h, main: id == main } }).collect()
}

struct Capture { sink: Arc<Sink>, latest: Arc<Mutex<Option<Shared<CFRetained<CVImageBuffer>>>>> }

define_class!(
    // SAFETY: NSObject alt sınıflanabilir; ivar'lar iş parçacığı güvenli.
    #[unsafe(super(NSObject))]
    #[name = "MacWinPortalCapture"]
    #[ivars = Capture]
    struct Output;

    unsafe impl NSObjectProtocol for Output {}

    unsafe impl SCStreamOutput for Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn on_sample(&self, _s: &SCStream, sb: &CMSampleBuffer, _t: SCStreamOutputType) {
            // Ekran değişmediyse görüntü taşımayan "idle" örnekleri gelir; atla.
            if let Some(img) = unsafe { sb.image_buffer() } {
                *self.ivars().latest.lock().unwrap() = Some(Shared(img));
                self.ivars().sink.mark_dirty();
            }
        }
    }
    unsafe impl SCStreamDelegate for Output {
        #[unsafe(method(stream:didStopWithError:))]
        fn on_stop(&self, _s: &SCStream, e: &NSError) {
            self.ivars().sink.stopped(e.localizedDescription().to_string());
        }
    }
);

pub struct Video { sink: Arc<Sink>, stream: Shared<Retained<SCStream>>, awake: Option<Child>, enc: Option<std::thread::JoinHandle<()>> }
impl Drop for Video {
    fn drop(&mut self) {
        self.sink.stop();
        unsafe { self.stream.0.stopCaptureWithCompletionHandler(None) };
        if let Some(t) = self.enc.take() { let _ = t.join(); }
        if let Some(c) = &mut self.awake { let _ = c.kill(); let _ = c.wait(); }
    }
}

fn shareable() -> Result<Shared<Retained<SCShareableContent>>, String> {
    let (tx, rx) = mpsc::channel();
    let b = RcBlock::new(move |c: *mut SCShareableContent, e: *mut NSError| {
        let r = match unsafe { Retained::retain(c) } {
            Some(c) => Ok(Shared(c)),
            None => Err(unsafe { e.as_ref() }.map(|e| e.localizedDescription().to_string()).unwrap_or("ekran listesi alınamadı".into())),
        };
        let _ = tx.send(r);
    });
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&b) };
    rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "ekran listesi zaman aşımı".to_string())?
}

pub fn start_video(display: u32, max_w: u32, fps: u32, sink: Arc<Sink>) -> Result<Video, String> {
    // Uykudaki ekranı uyandır, oturum boyunca açık tut.
    let _ = Command::new("caffeinate").args(["-u", "-t", "2"]).spawn().map(|mut c| std::thread::spawn(move || c.wait()));
    let awake = Command::new("caffeinate").arg("-d").spawn().ok();
    autoreleasepool(|_| unsafe {
        // İzin denetimi yanlış "yok" diyebilir; önce dene, asıl hatayı bildir.
        let content = shareable().map_err(|e| {
            eprintln!("Ekran alınamadı: {e} (izin={})", can_capture());
            if can_capture() { e } else { format!("Mac'te Ekran Kaydı izni bekleniyor: Sistem Ayarları > Gizlilik ve Güvenlik > Ekran Kaydı > MacWinPortalAgent. ({e})") }
        })?;
        let list = content.0.displays();
        let disp = list.iter().find(|d| d.displayID() == display).or_else(|| list.iter().next()).ok_or("ekran bulunamadı")?;
        let (pw, ph) = pixels(disp.displayID());
        let w = if max_w == 0 { pw } else { pw.min(max_w) } & !1;
        let h = ((ph as u64 * w as u64 / pw.max(1) as u64) as u32) & !1;
        let fps = fps.clamp(5, 60);

        let filter = SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &disp, &NSArray::new());
        let cfg = SCStreamConfiguration::new();
        cfg.setWidth(w as usize);
        cfg.setHeight(h as usize);
        cfg.setMinimumFrameInterval(CMTime::new(1, fps as i32));
        cfg.setPixelFormat(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange);
        cfg.setQueueDepth(6);
        cfg.setShowsCursor(false); // İmleci istemci çizer; gecikmesiz görünür.

        let latest = Arc::new(Mutex::new(None));
        let out: Retained<Output> = {
            let o = Output::alloc().set_ivars(Capture { sink: sink.clone(), latest: latest.clone() });
            msg_send![super(o), init]
        };
        let stream = SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &cfg, Some(ProtocolObject::from_ref(&*out)));
        let q = DispatchQueue::new("macwinportal.capture", None);
        stream.addStreamOutput_type_sampleHandlerQueue_error(ProtocolObject::from_ref(&*out), SCStreamOutputType::Screen, Some(&q))
            .map_err(|e| e.localizedDescription().to_string())?;

        let enc = Encoder::new(w, h, fps, sink.kbps(), sink.clone())?;
        let (tx, rx) = mpsc::channel();
        let b = RcBlock::new(move |e: *mut NSError| { let _ = tx.send(e.as_ref().map(|e| e.localizedDescription().to_string())); });
        stream.startCaptureWithCompletionHandler(Some(&b));
        if let Some(e) = rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "yakalama başlamadı")? { return Err(e); }

        // SCStream temsilciyi zayıf tutar; kodlayıcı iş parçacığı yaşadıkça `out` canlı kalır.
        let (s2, keep) = (sink.clone(), Shared(out));
        let t = std::thread::spawn(move || {
            let _keep = keep;
            let enc = enc;
            while let Some(kbps) = s2.wait() {
                let img = latest.lock().unwrap().take();
                if let Some(img) = img { enc.encode(&img.0, kbps); }
            }
        });
        Ok(Video { sink, stream: Shared(stream), awake, enc: Some(t) })
    })
}

struct EncCtx { sink: Arc<Sink>, w: u32, h: u32 }
struct Encoder { s: Shared<CFRetained<VTCompressionSession>>, ctx: *mut EncCtx, t0: Instant, kbps: std::cell::Cell<u32> }
unsafe impl Send for Encoder {}

impl Encoder {
    unsafe fn new(w: u32, h: u32, fps: u32, kbps: u32, sink: Arc<Sink>) -> Result<Encoder, String> {
        let ctx = Box::into_raw(Box::new(EncCtx { sink, w, h }));
        let spec = CFDictionary::from_slices(&[kVTVideoEncoderSpecification_EnableLowLatencyRateControl], &[kCFBooleanTrue.unwrap()]);
        let mut p: *mut VTCompressionSession = null_mut();
        // Önce düşük gecikme kipi, desteklenmiyorsa standart kip.
        for spec in [Some(spec.as_opaque()), None] {
            let st = VTCompressionSession::create(None, w as i32, h as i32, kCMVideoCodecType_H264, spec, None, None, Some(on_encoded), ctx.cast(), NonNull::from(&mut p));
            if st == 0 && !p.is_null() { break; }
            p = null_mut();
        }
        let Some(p) = NonNull::new(p) else { drop(Box::from_raw(ctx)); return Err("video kodlayıcı açılamadı".into()); };
        let e = Encoder { s: Shared(CFRetained::from_raw(p)), ctx, t0: Instant::now(), kbps: 0.into() };
        let yes: &CFType = kCFBooleanTrue.unwrap();
        let no: &CFType = kCFBooleanFalse.unwrap();
        e.set(kVTCompressionPropertyKey_RealTime, yes);
        e.set(kVTCompressionPropertyKey_AllowFrameReordering, no);
        e.set(kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_H264_High_AutoLevel);
        e.set(kVTCompressionPropertyKey_ExpectedFrameRate, &CFNumber::new_i32(fps as i32));
        // TCP kare kaybetmez; ara anahtar karelere gerek yok.
        e.set(kVTCompressionPropertyKey_MaxKeyFrameInterval, &CFNumber::new_i32(1_000_000));
        e.rate(kbps);
        e.s.0.prepare_to_encode_frames();
        Ok(e)
    }
    fn set(&self, k: &CFString, v: &CFType) { unsafe { VTSessionSetProperty(&self.s.0, k, Some(v)) }; }
    fn rate(&self, kbps: u32) {
        if self.kbps.replace(kbps) != kbps {
            self.set(unsafe { kVTCompressionPropertyKey_AverageBitRate }, &CFNumber::new_i32((kbps * 1000) as i32));
        }
    }
    fn encode(&self, img: &CVImageBuffer, kbps: u32) {
        self.rate(kbps);
        unsafe {
            let pts = CMTime::new(self.t0.elapsed().as_micros() as i64, 1_000_000);
            self.s.0.encode_frame(img, pts, kCMTimeInvalid, None, null_mut(), null_mut());
        }
    }
}
impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe {
            self.s.0.complete_frames(kCMTimeInvalid);
            self.s.0.invalidate();
            drop(Box::from_raw(self.ctx));
        }
    }
}

unsafe extern "C-unwind" fn on_encoded(ctx: *mut c_void, _: *mut c_void, st: i32, _: VTEncodeInfoFlags, sb: *mut CMSampleBuffer) {
    let ctx = &*(ctx as *const EncCtx);
    let Some(sb) = sb.as_ref().filter(|_| st == 0) else { return };
    // NotSync özniteliği yoksa anahtar karedir.
    let key = match sb.sample_attachments_array(false) {
        Some(a) if a.count() > 0 => {
            let d = a.value_at_index(0) as *const CFDictionary;
            !(*d).contains_ptr_key((kCMSampleAttachmentKey_NotSync as *const CFString).cast())
        }
        _ => true,
    };
    let mut out = Vec::new();
    if key {
        let Some(f) = sb.format_description() else { return };
        for i in 0..2 {
            let (mut p, mut n) = (null::<u8>(), 0usize);
            if CMVideoFormatDescriptionGetH264ParameterSetAtIndex(&f, i, &mut p, &mut n, null_mut(), null_mut()) != 0 { return; }
            let ps = std::slice::from_raw_parts(p, n);
            if i == 0 && n > 3 { ctx.sink.config(format!("avc1.{:02X}{:02X}{:02X}", ps[1], ps[2], ps[3]), ctx.w, ctx.h); }
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(ps);
        }
    }
    let Some(b) = sb.data_buffer() else { return };
    let mut raw = vec![0u8; b.data_length()];
    if raw.is_empty() || b.copy_data_bytes(0, raw.len(), NonNull::new_unchecked(raw.as_mut_ptr().cast())) != 0 { return; }
    avcc_to_annexb(&raw, &mut out);
    ctx.sink.frame(key, &out);
}

// ---------- klavye ve fare ----------

#[derive(Default)]
pub struct Input { display: u32, pos: (f64, f64), buttons: [bool; 3], keys: Vec<u16> }

fn flags(m: &Mods) -> CGEventFlags {
    let mut f = CGEventFlags(0);
    if m.shift { f.0 |= CGEventFlags::MaskShift.0 }
    if m.ctrl { f.0 |= CGEventFlags::MaskControl.0 }
    if m.alt { f.0 |= CGEventFlags::MaskAlternate.0 }
    if m.cmd { f.0 |= CGEventFlags::MaskCommand.0 }
    if m.caps { f.0 |= CGEventFlags::MaskAlphaShift.0 }
    f
}
fn post(e: Option<CFRetained<CGEvent>>) { CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref()); }

impl Input {
    pub fn set_display(&mut self, d: u32) { self.display = d; }
    fn point(&self) -> CGPoint {
        let b = CGDisplayBounds(if self.display == 0 { CGMainDisplayID() } else { self.display });
        CGPoint {
            x: b.origin.x + (self.pos.0.clamp(0., 1.) * b.size.width).min(b.size.width - 1.),
            y: b.origin.y + (self.pos.1.clamp(0., 1.) * b.size.height).min(b.size.height - 1.),
        }
    }
    pub fn mv(&mut self, x: f64, y: f64) {
        self.pos = (x, y);
        let (t, b) = match self.buttons {
            [true, ..] => (CGEventType::LeftMouseDragged, CGMouseButton::Left),
            [_, _, true] => (CGEventType::RightMouseDragged, CGMouseButton::Right),
            [_, true, _] => (CGEventType::OtherMouseDragged, CGMouseButton::Center),
            _ => (CGEventType::MouseMoved, CGMouseButton::Left),
        };
        post(CGEvent::new_mouse_event(None, t, self.point(), b));
    }
    /// button: 0 sol, 1 orta, 2 sağ
    pub fn button(&mut self, x: f64, y: f64, button: u8, down: bool, clicks: i64, m: &Mods) {
        let Some(st) = self.buttons.get_mut(button as usize) else { return };
        *st = down;
        self.pos = (x, y);
        let (t, b) = match (button, down) {
            (0, true) => (CGEventType::LeftMouseDown, CGMouseButton::Left),
            (0, false) => (CGEventType::LeftMouseUp, CGMouseButton::Left),
            (2, true) => (CGEventType::RightMouseDown, CGMouseButton::Right),
            (2, false) => (CGEventType::RightMouseUp, CGMouseButton::Right),
            (_, true) => (CGEventType::OtherMouseDown, CGMouseButton::Center),
            (_, false) => (CGEventType::OtherMouseUp, CGMouseButton::Center),
        };
        let e = CGEvent::new_mouse_event(None, t, self.point(), b);
        CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventClickState, clicks.max(1));
        CGEvent::set_flags(e.as_deref(), flags(m));
        post(e);
    }
    pub fn wheel(&mut self, dx: f64, dy: f64, m: &Mods) {
        let e = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 2, -dy as i32, -dx as i32, 0);
        CGEvent::set_flags(e.as_deref(), flags(m));
        post(e);
    }
    pub fn key(&mut self, vk: u16, down: bool, text: Option<&str>, m: &Mods) {
        let e = CGEvent::new_keyboard_event(None, vk, down);
        CGEvent::set_flags(e.as_deref(), flags(m));
        if let Some(t) = text {
            // Karakteri doğrudan ver: Mac'in klavye düzeninden bağımsız olarak ğ, ş, ı, @ doğru yazılır.
            let u: Vec<u16> = t.encode_utf16().collect();
            unsafe { CGEvent::keyboard_set_unicode_string(e.as_deref(), u.len() as _, u.as_ptr()) };
        }
        post(e);
        self.keys.retain(|k| *k != vk);
        if down { self.keys.push(vk); }
    }
    /// Bağlantı koparsa basılı tuş ve düğme kalmasın.
    pub fn release_all(&mut self) {
        for vk in std::mem::take(&mut self.keys) { self.key(vk, false, None, &Mods::default()); }
        for b in 0..3 { if self.buttons[b] { let (x, y) = self.pos; self.button(x, y, b as u8, false, 1, &Mods::default()); } }
    }
}

pub fn clip_count() -> isize { autoreleasepool(|_| NSPasteboard::generalPasteboard().changeCount()) }
pub fn clip_get() -> Option<String> {
    autoreleasepool(|_| NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString }).map(|s| s.to_string()))
}
pub fn clip_set(t: &str) {
    autoreleasepool(|_| {
        let p = NSPasteboard::generalPasteboard();
        p.clearContents();
        p.setString_forType(&NSString::from_str(t), unsafe { NSPasteboardTypeString });
    })
}
