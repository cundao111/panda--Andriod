//! All JNI entry points use the calling Java thread. No local reference escapes its native frame.
use super::{output::Output, service};
use input_types::Phase;
use jni::{
    objects::{JClass, JStaticMethodID, JString},
    signature::{Primitive, ReturnType},
    sys::{jint, jstring, jvalue},
    JNIEnv,
};
use std::io;
use touch_injector::{Display, Frame, FrameSink};
struct Framework<'a> {
    env: JNIEnv<'a>,
    class: JClass<'a>,
    touch: JStaticMethodID,
    display: Display,
}
impl Framework<'_> {
    fn call(&mut self, op: i32, slot: i32, x: i32, y: i32) -> bool {
        let args = [op, slot, x, y].map(|i| jvalue { i });
        // SAFETY: touch is resolved once on this exact class with signature (IIII)Z.
        // The owning Java native frame keeps the class alive on this calling thread.
        let result = unsafe {
            self.env.call_static_method_unchecked(
                &self.class,
                self.touch,
                ReturnType::Primitive(Primitive::Boolean),
                &args,
            )
        }
        .and_then(|r| r.z());
        if result.is_err() {
            let _ = self.env.exception_clear();
        }
        result.unwrap_or(false)
    }
}
impl FrameSink for Framework<'_> {
    fn submit(&mut self, frame: Frame<'_>) -> bool {
        let changes = frame.changes();
        for (i, t) in changes.iter().enumerate() {
            let (x, y) = self.display.pixel(t.at);
            // Operation 5 stages a coordinate only. The last update submits
            // one MotionEvent containing the coordinates of all active IDs.
            let op = if t.phase == Phase::Move && i + 1 < changes.len() {
                5
            } else {
                t.phase as i32
            };
            if !self.call(op, t.slot as i32, x, y) {
                return false;
            }
        }
        true
    }
}
impl Output for Framework<'_> {
    fn name(&self) -> &'static str {
        "MotionEvent"
    }
    fn setup(&mut self, d: Display) -> io::Result<()> {
        self.display = d;
        if self.call(3, 0, 0, 0) {
            Ok(())
        } else {
            Err(io::Error::other("InputManager unavailable"))
        }
    }
    fn stop(&mut self) {
        self.call(4, 0, 0, 0);
    }
}
#[no_mangle]
pub extern "system" fn Java_io_flowmap_app_Bridge_serve<'a>(
    mut env: JNIEnv<'a>,
    class: JClass<'a>,
    uid: jint,
    native: jint,
) -> jint {
    let result = if native != 0 {
        service::run_native(uid as u32)
    } else {
        let Ok(touch) = env.get_static_method_id(&class, "touch", "(IIII)Z") else {
            return -1;
        };
        let mut out = Framework {
            touch,
            env,
            class,
            display: Display {
                width: 2,
                height: 2,
                rotation: 0,
            },
        };
        service::serve(uid as u32, &mut out)
    };
    result
        .err()
        .map(|e| e.raw_os_error().unwrap_or(-1))
        .unwrap_or(0)
}
#[no_mangle]
pub extern "system" fn Java_io_flowmap_app_Bridge_validate(
    mut env: JNIEnv,
    _class: JClass,
    data: JString,
) -> jstring {
    let message = match env.get_string(&data) {
        Ok(value) => config_schema::Profile::parse(&String::from(value))
            .err()
            .unwrap_or_default(),
        Err(_) => return std::ptr::null_mut(),
    };
    env.new_string(message)
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

#[no_mangle]
pub extern "system" fn Java_io_flowmap_app_Bridge_convertLegacy(
    mut env: JNIEnv,
    _class: JClass,
    raw: JString,
    pkg: JString,
    scan: jint,
    width: jint,
    height: jint,
) -> jstring {
    let Ok(data) = env.get_string(&raw).map(String::from) else {
        return std::ptr::null_mut();
    };
    let Ok(target) = env.get_string(&pkg).map(String::from) else {
        return std::ptr::null_mut();
    };
    let result =
        config_schema::legacy::convert(&data, &target, scan == 1, width as u32, height as u32)
            .unwrap_or_else(|e| serde_json::json!({"error":e}));
    env.new_string(result.to_string())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

#[no_mangle]
pub extern "system" fn Java_io_flowmap_app_Bridge_validateWeapons(
    mut env: JNIEnv,
    _class: JClass,
    layout: JString,
    json: JString,
) -> jstring {
    let Ok(raw) = env.get_string(&layout).map(String::from) else {
        return std::ptr::null_mut();
    };
    let Ok(config) = env.get_string(&json).map(String::from) else {
        return std::ptr::null_mut();
    };
    let result = config_schema::Profile::parse(&raw)
        .and_then(|profile| config_schema::weapon::WeaponConfig::for_layout(&config, &profile));
    env.new_string(result.err().unwrap_or_default())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

// Build the selection list only when opening the editor, never per frame.
#[no_mangle]
pub extern "system" fn Java_io_flowmap_app_Bridge_builtinWeapons(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let entries: Vec<_> = weapon_vision::catalog().collect();
    serde_json::to_string(&entries)
        .ok()
        .and_then(|json| env.new_string(json).ok())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

// Every capture owns one HandlerThread. This avoids global native pointer handles
// and confines template decoding, image access and disposal to that thread.
use config_schema::weapon::{HudLayout, WeaponConfig};
use jni::objects::JByteBuffer;
use weapon_vision::{Label, Recognizer};
thread_local! {
    static HUD: std::cell::RefCell<Option<(Recognizer,HudLayout)>> = const {std::cell::RefCell::new(None)};
}

#[no_mangle]
pub extern "system" fn Java_io_flowmap_app_Bridge_prepareHud(
    mut env: JNIEnv,
    _class: JClass,
    json: JString,
    package: JString,
    root: JString,
) -> jstring {
    let result = (|| -> Result<(), String> {
        let mut read = |v: &JString| {
            env.get_string(v)
                .map(String::from)
                .map_err(|e| e.to_string())
        };
        let (json, pkg, root) = (read(&json)?, read(&package)?, read(&root)?);
        let cfg = WeaponConfig::parse(&json, &pkg)?;
        let layout = cfg.hud.ok_or("请先框选武器栏")?;
        if layout.active_marker.is_none()
            || cfg.vision.states.primary.is_empty()
            || cfg.vision.states.secondary.is_empty()
        {
            return Err("请录入两种选中标记".into());
        }
        let bank = Recognizer::load(&json, &pkg, std::path::Path::new(&root))?;
        bank.check_calibration()?;
        HUD.with(|cell| cell.replace(Some((bank, layout))));
        Ok(())
    })();
    env.new_string(result.err().unwrap_or_default())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

#[no_mangle]
pub extern "system" fn Java_io_flowmap_app_Bridge_readHud(
    env: JNIEnv,
    _class: JClass,
    buffer: JByteBuffer,
    width: jint,
    height: jint,
    stride: jint,
) -> jstring {
    let result = HUD.with(|cell| {
        let borrowed = cell.borrow();
        let (bank, layout) = borrowed.as_ref()?;
        with_frame(&env, &buffer, width, height, stride, |frame| {
            let h = bank.hud(frame, layout);
            let id = match h.held.label {
                Some(Label::Weapon(id)) => id.as_str(),
                _ => "",
            };
            let slot = match h.slot.label {
                Some(Label::Primary) => 1,
                Some(Label::Secondary) => 2,
                _ => 0,
            };
            serde_json::json!({"id":id,"slot":slot,"score":h.held.score,
            "marker":h.slot.score,"margin":h.held.score-h.held.runner_up})
            .to_string()
        })
    });
    result
        .and_then(|v| env.new_string(v).ok())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

#[no_mangle]
pub extern "system" fn Java_io_flowmap_app_Bridge_clearHud(_env: JNIEnv, _class: JClass) {
    HUD.with(|cell| cell.replace(None));
}

#[no_mangle]
pub extern "system" fn Java_io_flowmap_app_Bridge_probeHud(
    mut env: JNIEnv,
    _class: JClass,
    buffer: JByteBuffer,
    width: jint,
    height: jint,
    stride: jint,
    expected: JString,
) -> jstring {
    let Ok(expected) = env.get_string(&expected).map(String::from) else {
        return std::ptr::null_mut();
    };
    let result=HUD.with(|cell|{
        let borrowed=cell.borrow();
        let (bank,layout)=borrowed.as_ref()?;
        with_frame(&env,&buffer,width,height,stride,|frame|{
            let p=bank.probe(frame,layout,&expected);
            serde_json::json!({"correct":p.correct,"wrong":p.wrong,"rejected":p.rejected,"outside":p.outside,"no_slot":p.no_slot}).to_string()
        })
    });
    result
        .and_then(|v| env.new_string(v).ok())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

fn with_frame(
    env: &JNIEnv,
    buffer: &JByteBuffer,
    width: jint,
    height: jint,
    stride: jint,
    read: impl FnOnce(weapon_vision::Frame<'_>) -> String,
) -> Option<String> {
    let size = env.get_direct_buffer_capacity(buffer).ok()?;
    let ptr = env.get_direct_buffer_address(buffer).ok()?;
    if ptr.is_null() || size == 0 || size > isize::MAX as usize {
        return None;
    }
    // SAFETY: Bridge receives a direct ByteBuffer.slice() from the owning
    // thread. Image.use or a locally owned direct screenshot buffer keeps the pixels alive until
    // this synchronous call returns. Only the checked capacity is borrowed;
    // neither the buffer nor the Frame is retained by the recognizer.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, size) };
    let frame =
        weapon_vision::Frame::rgba(bytes, width as usize, height as usize, stride as usize)?;
    Some(read(frame))
}
