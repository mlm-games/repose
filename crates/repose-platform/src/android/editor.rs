use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use jni::objects::{JClass, JObject, JString, JValue};
use jni::refs::{Global, LoaderContext};
use jni::{EnvUnowned, NativeMethod, errors::ThrowRuntimeExAndDefault, jni_sig, jni_str};
use repose_app::ReposeRuntime;
use repose_core::{HitRegion, ImeAction, KeyboardCapitalization, KeyboardType};
use winit::platform::android::activity::AndroidApp;

static NEXT_SESSION: AtomicI64 = AtomicI64::new(1);
static EVENTS: Mutex<VecDeque<(i64, Event)>> = Mutex::new(VecDeque::new());

enum Event {
    Edit(i64, Value),
    Action(ImeAction),
    Selection(bool),
}

extern "system" fn native_selection(
    _env: EnvUnowned,
    _class: JClass,
    token: i64,
    select_all: jni::sys::jboolean,
) {
    enqueue(token, Event::Selection(select_all));
}

#[derive(Clone, Copy, PartialEq)]
struct Toolbar {
    id: u64,
    bounds: [i32; 4],
    can_select_all: bool,
}

impl Toolbar {
    fn current(rt: &ReposeRuntime) -> Option<Self> {
        let id = rt.sched.focused?;
        let hit = rt
            .frame_cache
            .as_ref()?
            .hit_regions
            .iter()
            .find(|hit| hit.id == id && !hit.disabled)?;
        let (anchor, can_select_all) = hit.text_selection.as_ref()?.toolbar_anchor()?;
        let origin = repose_ui::hit_region_transformed_origin(hit);
        let left = origin.x + anchor.x;
        let top = origin.y + anchor.y;
        let center = repose_core::Vec2 {
            x: left + anchor.w * 0.5,
            y: top + anchor.h * 0.5,
        };
        if !repose_ui::hit_region_contains(hit, center) {
            return None;
        }
        Some(Self {
            id,
            can_select_all,
            bounds: [
                left as i32,
                top as i32,
                (left + anchor.w).ceil() as i32,
                (top + anchor.h).ceil() as i32,
            ],
        })
    }
}

#[derive(Default, PartialEq)]
struct Value {
    text: String,
    selection: Range<usize>,
    composition: Option<Range<usize>>,
}

fn byte_index(text: &str, index: i32) -> usize {
    let mut units = index.max(0) as usize;
    for (byte, ch) in text.char_indices() {
        if units < ch.len_utf16() {
            return byte;
        }
        units -= ch.len_utf16();
    }
    text.len()
}

fn utf16_index(text: &str, index: usize) -> i32 {
    text[..text.floor_char_boundary(index.min(text.len()))]
        .encode_utf16()
        .count() as i32
}

fn enqueue(session: i64, event: Event) {
    EVENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back((session, event));
    crate::wake_event_loop();
}

extern "system" fn native_edit(
    mut env: EnvUnowned,
    _class: JClass,
    session: i64,
    revision: i64,
    text: JString,
    start: i32,
    end: i32,
    left: i32,
    right: i32,
) {
    env.with_env(|env| -> jni::errors::Result<()> {
        let text = text.try_to_string(env)?;
        let selection = byte_index(&text, start)..byte_index(&text, end);
        let composition =
            (left >= 0 && right > left).then(|| byte_index(&text, left)..byte_index(&text, right));
        enqueue(
            session,
            Event::Edit(
                revision,
                Value {
                    text,
                    selection,
                    composition,
                },
            ),
        );
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

extern "system" fn native_action(_env: EnvUnowned, _class: JClass, session: i64, action: i32) {
    enqueue(
        session,
        Event::Action(match action {
            2 => ImeAction::Go,
            3 => ImeAction::Search,
            4 => ImeAction::Send,
            5 => ImeAction::Next,
            6 => ImeAction::Done,
            7 => ImeAction::Previous,
            _ => ImeAction::Default,
        }),
    );
}

#[derive(Default, Copy, Clone, PartialEq)]
struct EditorInfo {
    input_type: i32,
    options: i32,
}

impl EditorInfo {
    fn for_field(hit: &HitRegion) -> Self {
        use KeyboardType::*;
        let mut input_type = match hit.keyboard_type {
            Unspecified | Text | Ascii => 0x01,
            Uri => 0x11,
            Email => 0x21,
            EmailSubject => 0x31,
            ShortMessage => 0x41,
            LongMessage => 0x51,
            PersonName => 0x61,
            PostalAddress => 0x71,
            Password => 0x81,
            PasswordVisible => 0x91,
            Filter => 0xb1,
            Phonetic => 0xc1,
            Number => 0x02,
            NumberPassword => 0x12,
            NumberSigned => 0x1002,
            NumberPasswordSigned => 0x1012,
            Decimal => 0x2002,
            DecimalPassword => 0x2012,
            DecimalSigned => 0x3002,
            DecimalPasswordSigned => 0x3012,
            Phone => 0x03,
            DateTime => 0x04,
            Date => 0x14,
            Time => 0x24,
        };
        let mut options = 0x0200_0000
            | match hit.ime_action {
                ImeAction::Unspecified | ImeAction::Default if hit.tf_multiline => 0,
                ImeAction::None => 1,
                ImeAction::Go => 2,
                ImeAction::Search => 3,
                ImeAction::Send => 4,
                ImeAction::Next => 5,
                ImeAction::Done | ImeAction::Unspecified | ImeAction::Default => 6,
                ImeAction::Previous => 7,
            };
        if hit.keyboard_type == Ascii {
            options |= i32::MIN;
        }
        if input_type & 0xf == 1 {
            if hit.tf_multiline {
                input_type |= 0x20000;
                if options & 0xff == 0 {
                    options |= 0x4000_0000;
                }
            }
            input_type |= match hit.capitalization {
                KeyboardCapitalization::Characters => 0x1000,
                KeyboardCapitalization::Words => 0x2000,
                KeyboardCapitalization::Sentences => 0x4000,
                _ => 0,
            };
            if hit.auto_correct.unwrap_or(true) {
                input_type |= 0x8000;
            }
        }
        Self {
            input_type,
            options,
        }
    }
}

pub(super) struct Editor {
    app: AndroidApp,
    class: Option<Global<JClass<'static>>>,
    toolbar: Option<Toolbar>,
    toolbar_token: i64,
    field: Option<u64>,
    session: i64,
    revision: i64,
    value: Value,
    info: EditorInfo,
    action: Option<ImeAction>,
}

impl Editor {
    pub fn new(app: AndroidApp) -> Self {
        let class = jni_min_helper::jni_with_env(|env| {
            let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr() as *mut _) };
            let class = LoaderContext::FromObject(&activity).load_class(
                env,
                jni_str!("rust.repose.ReposeEditor"),
                true,
            )?;
            unsafe {
                env.register_native_methods(
                    &class,
                    &[
                        NativeMethod::from_raw_parts(
                            jni_str!("nativeEdit"),
                            jni_str!("(JJLjava/lang/String;IIII)V"),
                            native_edit as *mut _,
                        ),
                        NativeMethod::from_raw_parts(
                            jni_str!("nativeAction"),
                            jni_str!("(JI)V"),
                            native_action as *mut _,
                        ),
                        NativeMethod::from_raw_parts(
                            jni_str!("nativeSelection"),
                            jni_str!("(JZ)V"),
                            native_selection as *mut _,
                        ),
                    ],
                )?;
            }
            env.new_global_ref(class)
        })
        .inspect_err(|e| log::warn!("Android input connection unavailable: {e}"))
        .ok();
        Self {
            app,
            class,
            toolbar: None,
            toolbar_token: 0,
            field: None,
            session: 0,
            revision: 0,
            value: Value::default(),
            info: EditorInfo::default(),
            action: None,
        }
    }

    fn focused(&self, rt: &ReposeRuntime) -> bool {
        self.field.is_some() && self.field == rt.sched.focused.map(|id| rt.tf_key_of(id))
    }

    pub fn drain(&mut self, rt: &mut ReposeRuntime) {
        while self.action.is_none() {
            let next = EVENTS.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
            let Some((session, event)) = next else { break };
            match event {
                Event::Selection(select_all) => {
                    if session == self.toolbar_token
                        && self.toolbar.is_some()
                        && Toolbar::current(rt) == self.toolbar
                    {
                        use repose_core::shortcuts::Action;
                        rt.dispatch_action(if select_all {
                            Action::SelectAll
                        } else {
                            Action::Copy
                        });
                    }
                }
                Event::Edit(revision, value) if session == self.session && self.focused(rt) => {
                    self.revision = revision;
                    rt.apply_ime_edit(
                        value.text.clone(),
                        value.selection.clone(),
                        value.composition.clone(),
                    );
                    self.value = value;
                }
                Event::Action(action) if session == self.session && self.focused(rt) => {
                    self.action = Some(action);
                    repose_core::request_frame();
                }
                _ => {}
            }
        }
    }

    pub fn after_frame(&mut self, rt: &mut ReposeRuntime) {
        self.update_toolbar(Toolbar::current(rt));
        if let Some(action) = self.action.take()
            && self.focused(rt)
        {
            rt.perform_ime_action(action);
        }
    }

    pub fn hide_toolbar(&mut self) {
        self.update_toolbar(None);
    }

    fn update_toolbar(&mut self, toolbar: Option<Toolbar>) {
        let Some(class) = &self.class else { return };
        if self.toolbar == toolbar {
            return;
        }
        let token = toolbar.map_or(0, |_| NEXT_SESSION.fetch_add(1, Ordering::Relaxed));
        let [left, top, right, bottom] = toolbar.map_or([0; 4], |t| t.bounds);
        let result = jni_min_helper::jni_with_env(|env| {
            let activity = unsafe { JObject::from_raw(env, self.app.activity_as_ptr() as *mut _) };
            env.call_static_method(
                &**class,
                jni_str!("toolbar"),
                jni_sig!("(Landroid/app/Activity;JIIIIZ)V"),
                &[
                    JValue::Object(&activity),
                    JValue::Long(token),
                    JValue::Int(left),
                    JValue::Int(top),
                    JValue::Int(right),
                    JValue::Int(bottom),
                    JValue::Bool(toolbar.is_some_and(|t| t.can_select_all)),
                ],
            )?;
            env.exception_catch()?;
            Ok(())
        });
        if let Err(error) = result {
            log::warn!("Android text toolbar unavailable: {error}");
            return;
        }
        self.toolbar = toolbar;
        self.toolbar_token = token;
    }

    pub fn sync(&mut self, rt: &ReposeRuntime, target: Option<u64>, force: bool) -> bool {
        let hide = repose_core::take_hide_keyboard_request();
        if self.class.is_none() {
            return false;
        }
        let Some((field, hit, state)) = target.and_then(|id| {
            let hit = rt
                .frame_cache
                .as_ref()?
                .hit_regions
                .iter()
                .find(|hit| hit.id == id)?;
            let field = hit.tf_state_key.unwrap_or(id);
            Some((field, hit, rt.textfield_states.get(&field)?))
        }) else {
            if self.field.take().is_some() {
                self.session = 0;
                self.action = None;
                self.value = Value::default();
                self.send(-1);
            }
            return false;
        };
        let state = state.borrow();
        let info = EditorInfo::for_field(hit);
        let new_field = self.field != Some(field);
        if !new_field
            && !force
            && !hide
            && self.info == info
            && self.value.text == state.text
            && self.value.selection == state.selection
            && self.value.composition == state.composition
        {
            return true;
        }
        if new_field || self.value.text != state.text {
            self.field = Some(field);
            self.session = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
            self.revision = 0;
            if new_field {
                self.action = None;
            }
        }
        self.info = info;
        if self.value.text != state.text {
            self.value.text = state.text.clone();
        }
        self.value.selection = state.selection.clone();
        self.value.composition = state.composition.clone();
        drop(state);
        self.send(if hide {
            -1
        } else if new_field || force {
            1
        } else {
            0
        })
    }

    fn send(&self, visibility: i32) -> bool {
        let Some(class) = &self.class else {
            return false;
        };
        let Value {
            text,
            selection,
            composition,
        } = &self.value;
        let index = |offset| JValue::Int(utf16_index(text, offset));
        let result = jni_min_helper::jni_with_env(|env| {
            let activity = unsafe { JObject::from_raw(env, self.app.activity_as_ptr() as *mut _) };
            let value = env.new_string(text)?;
            env.call_static_method(
                &**class,
                jni_str!("sync"),
                jni_sig!("(Landroid/app/Activity;JJLjava/lang/String;IIIIIII)V"),
                &[
                    JValue::Object(&activity),
                    JValue::Long(self.session),
                    JValue::Long(self.revision),
                    JValue::Object(&value),
                    index(selection.start),
                    index(selection.end),
                    composition
                        .as_ref()
                        .map_or(JValue::Int(-1), |r| index(r.start)),
                    composition
                        .as_ref()
                        .map_or(JValue::Int(-1), |r| index(r.end)),
                    JValue::Int(self.info.input_type),
                    JValue::Int(self.info.options),
                    JValue::Int(visibility),
                ],
            )?;
            env.exception_catch()?;
            Ok(())
        });
        if let Err(error) = result {
            log::warn!("Android text input unavailable: {error}");
            return false;
        }
        true
    }
}
