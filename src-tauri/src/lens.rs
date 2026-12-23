//! VEX Lens: the window that shows what is in the part of the screen the user selected.
//!
//! The screen is read once, after the user asks (shortcut, tray, launcher, assistant), by `screenshot::select_for_lens`.
//! The selected picture is held in memory only and dropped when the window closes. Reading text and QR codes happens on
//! this PC. A picture or its text goes to an AI provider only when the user picks an AI action, and to one that is not on
//! this PC only after they allowed it; the same goes for the optional web search with Google Cloud Vision.

use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use vex_core::{
    ai,
    clipboard::{
        image::{encode_png, thumbnail},
        RawImage,
    },
    lens::{self, Code, CodeAt, Task, WebMatches},
    screenshot::{
        crop, place_beside,
        text::{Area, WordAt},
        Rect,
    },
    secrets::clean_key,
    settings::{Ai, AiProvider, Lens as LensSettings},
};

use crate::{ai as ai_service, ai::AiService, screenshot, AppState};

pub const LENS: &str = "lens";
const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 700.0;
/// The picture shown in the window; the full one stays here.
const SHOWN_EDGE: u32 = 1000;

#[derive(Default)]
pub struct Lens {
    held: Mutex<Option<Held>>,
    next: AtomicU64,
    /// The window is being made: two at once would be refused.
    making: Mutex<()>,
    /// Which Ollama models take pictures, once asked.
    sees: Mutex<HashMap<String, bool>>,
}

struct Held {
    id: u64,
    picture: Arc<RawImage>,
    /// The whole selection, while a part of it is looked at.
    whole: Option<Arc<RawImage>>,
    found: Option<Found>,
    /// The only addresses `lens_open` opens.
    links: HashSet<String>,
    conversation: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    id: u64,
    image: String,
    width: u32,
    height: u32,
    /// This is a part of what was selected on the screen.
    part: bool,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    text: String,
    /// Why no text could be read, when that is not simply because there is none.
    text_problem: Option<String>,
    /// Where each word is on the picture.
    words: Vec<WordAt>,
    codes: Vec<CodeAt>,
    links: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    provider: String,
    model: String,
    /// What is missing, in words the user can act on.
    problem: Option<String>,
    /// The model runs on this PC, so nothing leaves it.
    local: bool,
    /// Sending to this provider is allowed in Settings.
    allowed: bool,
    /// The model takes pictures. Without that only the text is used.
    sees: bool,
    /// "Find it on the web" is on and has a key.
    web: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    request_id: u64,
    /// The question as it is shown.
    message: String,
    /// The picture went along, not only its text.
    picture: bool,
    cut: bool,
}

/// The error text of a failed connection is not shown: it could hold more than the user can use.
const UNREACHABLE: &str = "Google Cloud Vision could not be reached. Check your internet connection.";
const GONE: &str = "There is nothing to look at any more. Press the shortcut again.";

fn settings(app: &AppHandle) -> (LensSettings, Ai) {
    let state = app.state::<AppState>();
    let s = state.settings.lock().unwrap();
    let mut ai = s.ai.clone();
    if !s.lens.model.is_empty() {
        ai.models.insert(ai.provider.id().to_string(), s.lens.model.clone());
    }
    (s.lens.clone(), ai)
}

/// Whether requests stay on this PC.
fn is_local(ai: &Ai) -> bool {
    ai.provider == AiProvider::Ollama && ai::endpoint_is_local(&ai.ollama_endpoint)
}

impl Lens {
    fn with<T>(&self, f: impl FnOnce(&mut Held) -> T) -> Result<T, String> {
        self.held.lock().unwrap().as_mut().map(f).ok_or_else(|| GONE.to_string())
    }

    /// Ollama is asked once per model. Other providers do not say, and refuse by themselves with a clear message.
    fn sees(&self, svc: &AiService, ai: &Ai) -> bool {
        let model = ai.model_for(ai.provider).unwrap_or("");
        if ai.provider != AiProvider::Ollama || model.is_empty() {
            return true;
        }
        let name = format!("{} {model}", ai.ollama_endpoint);
        if let Some(known) = self.sees.lock().unwrap().get(&name) {
            return *known;
        }
        let told = svc.fetch(&lens::show_request(&ai.ollama_endpoint, model), false).ok().filter(|r| r.0 == 200).and_then(|r| lens::parse_sees(&r.1));
        if let Some(known) = told {
            self.sees.lock().unwrap().insert(name, known);
        }
        told.unwrap_or(true)
    }

    /// The text and codes in the picture, read on the first call.
    fn read(&self) -> Result<Found, String> {
        let (id, picture) = self.with(|h| (h.id, h.picture.clone()))?;
        if let Some(found) = self.with(|h| h.found.clone())? {
            return Ok(found);
        }
        let mut found = Found { codes: lens::read_codes(&picture), ..Default::default() };
        match screenshot::recognize(&picture) {
            Ok(r) => (found.text, found.words) = (r.text, r.at),
            Err(e) => found.text_problem = Some(e),
        }
        found.links = lens::links_in(&found.text);
        self.with(|h| {
            if h.id == id {
                h.links.extend(found.links.iter().cloned());
                h.links.extend(found.codes.iter().filter_map(|c| if let Code::Link { url } = &c.code { Some(url.clone()) } else { None }));
                h.found = Some(found.clone());
            }
        })?;
        Ok(found)
    }
}

/// Show a picture in the Lens window, in place of whatever it held. `area` is where it was on which screen.
pub fn show(app: &AppHandle, picture: RawImage, area: Option<(Rect, (Rect, f64))>) -> Result<(), String> {
    hold(app, Arc::new(picture), None);
    let window = window(app).map_err(|e| format!("The Lens window could not be opened: {e}"))?;
    if let Some((area, (screen, scale))) = area {
        let (w, h) = ((WIDTH * scale) as u32, (HEIGHT * scale) as u32);
        let (x, y) = place_beside(&area, &screen, w, h, (12.0 * scale) as i32);
        // Twice, because crossing to a display with another scale makes Windows change the size.
        for _ in 0..2 {
            let _ = window.set_position(PhysicalPosition::new(x, y));
            let _ = window.set_size(PhysicalSize::new(w, h));
        }
    }
    let _ = window.show();
    let _ = window.set_focus();
    Ok(())
}

/// Look at this from now on. What was held before, and the conversation about it, is gone.
fn hold(app: &AppHandle, picture: Arc<RawImage>, whole: Option<Arc<RawImage>>) {
    forget(app);
    let l = app.state::<Lens>();
    *l.held.lock().unwrap() = Some(Held { id: l.next.fetch_add(1, Ordering::SeqCst) + 1, picture, whole, found: None, links: HashSet::new(), conversation: None });
    let _ = app.emit_to(LENS, "lens-new", ());
}

fn window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let l = app.state::<Lens>();
    let _one = l.making.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = app.get_webview_window(LENS) {
        return Ok(w);
    }
    WebviewWindowBuilder::new(app, LENS, WebviewUrl::App("lens.html".into()))
        .title("VEX Lens")
        .inner_size(WIDTH, HEIGHT)
        .min_inner_size(380.0, 420.0)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .shadow(false)
        .visible(false)
        .center()
        .build()
}

/// Have the window ready, hidden, while the user is still selecting. If the selection was given up before the window
/// was there, it goes again; the waits are for a selection that is just being handed over.
pub fn warm(app: &AppHandle) {
    let _ = window(app);
    for _ in 0..2 {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        if screenshot::selecting(app) || app.state::<Lens>().with(|_| ()).is_ok() {
            return;
        }
    }
    if let Some(w) = app.get_webview_window(LENS) {
        let _ = w.close();
    }
}

/// A new selection was given up: the window comes back with what it had, or closes if it had nothing.
pub fn show_again(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LENS) {
        if app.state::<Lens>().with(|_| ()).is_err() {
            let _ = w.close();
            return;
        }
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Drop the picture, and the conversation about it, with an answer that may still be coming in.
pub fn forget(app: &AppHandle) {
    let held = app.state::<Lens>().held.lock().unwrap().take();
    if let Some(id) = held.and_then(|h| h.conversation) {
        let svc = app.state::<Arc<AiService>>();
        svc.cancel_in(&id);
        let _ = svc.chat_delete(&id);
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------- commands

#[tauri::command]
pub async fn lens_start(app: AppHandle) -> Result<(), String> {
    blocking(move || screenshot::select_for_lens(&app)).await
}

/// Look at a screenshot VEX already holds.
#[tauri::command]
pub async fn lens_open_shot(app: AppHandle, shots: State<'_, screenshot::Shots>, id: u64) -> Result<(), String> {
    let picture = screenshot::picture(&shots, id)?;
    show(&app, picture, None)
}

#[tauri::command]
pub async fn lens_view(lens: State<'_, Lens>) -> Result<View, String> {
    let (id, p, part) = lens.with(|h| (h.id, h.picture.clone(), h.whole.is_some()))?;
    blocking(move || Ok(View { id, part, image: screenshot::data_url(&encode_png(&thumbnail(&p, SHOWN_EDGE))?), width: p.width, height: p.height })).await
}

/// Look at a part of the picture only. The rest is kept, so the user can go back to it.
#[tauri::command]
pub async fn lens_focus(app: AppHandle, area: Area) -> Result<(), String> {
    blocking(move || {
        let (picture, whole) = app.state::<Lens>().with(|h| (h.picture.clone(), h.whole.clone()))?;
        let part = crop(&picture, (0, 0), &part_of(picture.width, picture.height, area)?).ok_or("That part is outside the picture.")?;
        hold(&app, Arc::new(part), Some(whole.unwrap_or(picture)));
        Ok(())
    })
    .await
}

/// Back to everything that was selected.
#[tauri::command]
pub async fn lens_whole(app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let whole = app.state::<Lens>().with(|h| h.whole.clone())?.ok_or("This is all that was selected.")?;
        hold(&app, whole, None);
        Ok(())
    })
    .await
}

/// Parts of a picture's width and height, as whole pixels. Too small a part is refused.
fn part_of(w: u32, h: u32, a: Area) -> Result<Rect, String> {
    let small = || "Choose a larger part.".to_string();
    if ![a.x, a.y, a.w, a.h].iter().all(|v| v.is_finite()) {
        return Err(small());
    }
    let at = |v: f32, n: u32| (v.clamp(0.0, 1.0) * n as f32).round() as i32;
    let (x0, y0, x1, y1) = (at(a.x, w), at(a.y, h), at(a.x + a.w, w), at(a.y + a.h, h));
    if x1 - x0 < 8 || y1 - y0 < 8 {
        return Err(small());
    }
    Ok(Rect::new(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32))
}

/// Keep text from the picture as a note.
#[tauri::command]
pub async fn lens_note(app: AppHandle, text: String) -> Result<(), String> {
    blocking(move || app.state::<crate::hub::HubHandle>().add_note(&app, &text)).await
}

#[tauri::command]
pub async fn lens_read(app: AppHandle) -> Result<Found, String> {
    blocking(move || app.state::<Lens>().read()).await
}

#[tauri::command]
pub async fn lens_info(app: AppHandle) -> Result<Info, String> {
    blocking(move || {
        let (cfg, ai) = settings(&app);
        let svc = app.state::<Arc<AiService>>();
        let model = ai.model_for(ai.provider).unwrap_or("").to_string();
        let name = ai::display_name(ai.provider).to_string();
        let problem = if model.is_empty() {
            Some("No AI model is chosen. Pick one in Settings > Assistant.".to_string())
        } else if ai::key_required(ai.provider) && !svc.key_status(ai.provider).unwrap_or(false) {
            Some(format!("No API key is saved for {name}. Add one in Settings > Assistant."))
        } else {
            None
        };
        let local = is_local(&ai);
        let sees = problem.is_some() || app.state::<Lens>().sees(&svc, &ai);
        Ok(Info { provider: name, model, problem, local, allowed: local || cfg.cloud, sees, web: cfg.web_matches && svc.secrets().get(lens::VISION_KEY)?.is_some() })
    })
    .await
}

/// Ask the assistant's provider about the picture. `once` is the user's permission for this one time.
#[tauri::command]
pub async fn lens_ask(app: AppHandle, task: Task, once: bool) -> Result<Asked, String> {
    blocking(move || {
        let (cfg, ai) = settings(&app);
        if !(is_local(&ai) || cfg.cloud || once) {
            return Err(format!("VEX has not been allowed to send this to {}.", ai::display_name(ai.provider)));
        }
        let (l, svc) = (app.state::<Lens>(), app.state::<Arc<AiService>>().inner().clone());
        let sees = l.sees(&svc, &ai);
        let found = l.read()?;
        let (picture, conversation) = l.with(|h| (h.picture.clone(), h.conversation.clone()))?;
        let room = ai::context_cap(ai.provider, ai.ollama_num_ctx).saturating_sub(lens::INSTRUCTIONS).max(200);
        let r = lens::request(&task, &found.text, sees, conversation.is_none(), room)?;
        let jpg = if r.picture { Some(Arc::<str>::from(lens::for_model(&picture)?)) } else { None };
        let prep = svc.prepare_lens(&ai, conversation, &r, jpg)?;
        let (request_id, id) = (prep.request_id, prep.conversation_id.clone());
        l.with(|h| h.conversation = Some(id))?;
        run(&app, svc, prep)?;
        Ok(Asked { request_id, message: r.message, picture: r.picture, cut: r.cut })
    })
    .await
}

fn run(app: &AppHandle, svc: Arc<AiService>, prep: ai_service::Prepared) -> Result<(), String> {
    let (worker, handle) = (svc.clone(), app.clone());
    let started = std::thread::Builder::new().name("vex-lens-ai".into()).spawn(move || {
        worker.execute(prep, &mut |ev| {
            let _ = handle.emit_to(LENS, "lens-ai-event", ev);
        });
    });
    started.map(|_| ()).map_err(|e| {
        svc.cancel();
        svc.release_active();
        format!("Couldn't start the request: {e}")
    })
}

/// Answer the last question once more. It sends what was sent for it, so it needs the same permission.
#[tauri::command]
pub async fn lens_again(app: AppHandle, once: bool) -> Result<u64, String> {
    blocking(move || {
        let (cfg, ai) = settings(&app);
        if !(is_local(&ai) || cfg.cloud || once) {
            return Err(format!("VEX has not been allowed to send this to {}.", ai::display_name(ai.provider)));
        }
        let id = app.state::<Lens>().with(|h| h.conversation.clone())?.ok_or("Ask something first.")?;
        let svc = app.state::<Arc<AiService>>().inner().clone();
        let prep = svc.prepare_again(&ai, &id)?;
        let request_id = prep.request_id;
        run(&app, svc, prep)?;
        Ok(request_id)
    })
    .await
}

/// Stop the answer about this picture (and no other request of the assistant's).
#[tauri::command]
pub fn lens_stop(app: AppHandle) {
    if let Ok(Some(id)) = app.state::<Lens>().with(|h| h.conversation.clone()) {
        app.state::<Arc<AiService>>().cancel_in(&id);
    }
}

/// Go on in the assistant: the conversation becomes a saved chat (its text, not the picture) and opens on the island.
#[tauri::command]
pub async fn lens_keep(app: AppHandle) -> Result<(), String> {
    let l = app.state::<Lens>();
    let id = l.with(|h| h.conversation.clone())?.ok_or("Ask something first.")?;
    app.state::<Arc<AiService>>().chat_keep(&id)?;
    l.with(|h| h.conversation = None)?;
    crate::reveal_island(&app);
    let _ = app.emit("assistant-open", id);
    lens_close(app.clone());
    Ok(())
}

/// Where the same picture is on the web, by Google Cloud Vision with the user's own key.
#[tauri::command]
pub async fn lens_web(app: AppHandle) -> Result<WebMatches, String> {
    blocking(move || {
        if !settings(&app).0.web_matches {
            return Err("Finding pictures on the web is switched off in Settings > Lens.".into());
        }
        let (l, svc) = (app.state::<Lens>(), app.state::<Arc<AiService>>());
        let key = svc.secrets().get(lens::VISION_KEY)?.ok_or("Add your Google Cloud Vision key in Settings > Lens.")?;
        let picture = l.with(|h| h.picture.clone())?;
        let spec = lens::web_request(&lens::for_model(&picture)?, &key);
        let (status, body) = svc.fetch(&spec, true).map_err(|_| UNREACHABLE.to_string())?;
        let found = lens::parse_web(status, &body)?;
        l.with(|h| h.links.extend(found.pages.iter().map(|p| p.url.clone())))?;
        Ok(found)
    })
    .await
}

/// Open a link that was found in the picture or by the web search. Nothing else.
#[tauri::command]
pub fn lens_open(lens: State<Lens>, url: String) -> Result<(), String> {
    if !lens.with(|h| h.links.contains(&url))? {
        return Err("That link is not from this picture.".into());
    }
    crate::launcher::open_link(&url)
}

#[tauri::command]
pub fn lens_search(app: AppHandle, text: String) -> Result<(), String> {
    let l = app.state::<AppState>().settings.lock().unwrap().launcher.clone();
    let words: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
    let url = vex_core::launcher::commands::web_search_url(l.web_engine, &l.custom_engine, &words).ok_or("There is nothing to search for.")?;
    crate::launcher::open_link(&url)
}

/// Google has no public way to hand a picture to Lens, so this copies it and opens the page where it can be pasted.
#[tauri::command]
pub async fn lens_picture_search(app: AppHandle) -> Result<(), String> {
    lens_copy_picture(app).await?;
    crate::launcher::open_link("https://images.google.com/")
}

#[tauri::command]
pub async fn lens_copy_picture(app: AppHandle) -> Result<(), String> {
    let picture = app.state::<Lens>().with(|h| h.picture.clone())?;
    blocking(move || screenshot::copy_to_clipboard(&picture, &encode_png(&picture)?)).await
}

/// Keep the picture with the other screenshots.
#[tauri::command]
pub async fn lens_save_picture(app: AppHandle) -> Result<(), String> {
    let picture = app.state::<Lens>().with(|h| h.picture.clone())?;
    blocking(move || screenshot::finish(&app, (*picture).clone()).map(|_| ())).await
}

#[tauri::command]
pub fn lens_close(app: AppHandle) {
    if let Some(w) = app.get_webview_window(LENS) {
        let _ = w.close();
    }
}

#[tauri::command]
pub fn lens_key_status(svc: State<Arc<AiService>>) -> Result<bool, String> {
    Ok(svc.secrets().get(lens::VISION_KEY)?.is_some())
}

#[tauri::command]
pub fn lens_set_key(svc: State<Arc<AiService>>, key: String) -> Result<(), String> {
    svc.secrets().set(lens::VISION_KEY, &clean_key(&key)?)
}

/// Ask Google whether the saved key works. No picture is sent.
#[tauri::command]
pub async fn lens_check_key(app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let svc = app.state::<Arc<AiService>>();
        let key = svc.secrets().get(lens::VISION_KEY)?.ok_or("Save a key first.")?;
        let (status, body) = svc.fetch(&lens::key_check_request(&key), true).map_err(|_| UNREACHABLE.to_string())?;
        lens::parse_key_check(status, &body)
    })
    .await
}

#[tauri::command]
pub fn lens_clear_key(svc: State<Arc<AiService>>) -> Result<(), String> {
    svc.secrets().delete(lens::VISION_KEY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_local_ollama_counts_as_staying_on_this_pc() {
        let mut a = Ai { provider: AiProvider::Ollama, ..Ai::default() };
        assert!(is_local(&a));
        a.ollama_endpoint = "http://192.168.1.9:11434".into();
        assert!(!is_local(&a));
        a = Ai { provider: AiProvider::OpenAiCompatible, compatible_base_url: "http://localhost:1234/v1".into(), ..Ai::default() };
        assert!(!is_local(&a), "what is behind another server is not known");
    }

    #[test]
    fn a_part_is_cut_in_whole_pixels() {
        let a = |x, y, w, h| part_of(200, 100, Area { x, y, w, h });
        assert_eq!(a(0.25, 0.1, 0.5, 0.5).unwrap(), Rect::new(50, 10, 100, 50));
        assert_eq!(a(-1.0, 0.0, 9.0, 9.0).unwrap(), Rect::new(0, 0, 200, 100), "never outside the picture");
        assert!(a(0.5, 0.5, 0.01, 0.4).is_err() && a(f32::NAN, 0.0, 1.0, 1.0).is_err() && a(1.0, 1.0, 1.0, 1.0).is_err());
    }

    #[test]
    fn links_come_only_from_what_was_found() {
        let l = Lens::default();
        assert!(l.read().is_err() && l.with(|_| ()).is_err());
        *l.held.lock().unwrap() = Some(Held { id: 1, picture: Arc::new(RawImage::new(40, 40, vec![255; 6400]).unwrap()), whole: None, found: None, links: HashSet::new(), conversation: None });
        let found = l.read().unwrap();
        assert!(found.codes.is_empty() && found.text.is_empty());
        assert!(!l.with(|h| h.links.contains("https://evil.example/")).unwrap());
        assert!(l.with(|h| h.found.is_some()).unwrap(), "read once");
    }

    /// The whole way from the screen to the answer, on a real Windows desktop: a QR code and a line of text are put on the
    /// screen, captured the way a selection is, and read. CI runs it in the step that shows its output.
    #[cfg(windows)]
    #[test]
    #[ignore = "draws on the real screen; CI runs it as a separate step"]
    fn what_is_on_the_screen_is_captured_and_read() {
        let area = Rect { x: 40, y: 40, w: 640, h: 300 };
        crate::ocr_windows::tests::draw_on_screen(&area, "Lens reads this line", "https://example.com/from-the-screen");
        let picture = crate::screenshot_windows::capture_rect(&area).unwrap();
        let l = Lens::default();
        *l.held.lock().unwrap() = Some(Held { id: 1, picture: Arc::new(picture), whole: None, found: None, links: HashSet::new(), conversation: None });
        let found = l.read().unwrap();
        println!("LENS ON THE REAL SCREEN: codes {:?}, text {:?}, problem {:?}", found.codes, found.text, found.text_problem);
        assert_eq!(found.codes.iter().map(|c| c.code.clone()).collect::<Vec<_>>(), [Code::Link { url: "https://example.com/from-the-screen".into() }]);
        assert!(found.text.contains("Lens reads this line"), "{:?} {:?}", found.text, found.text_problem);
        println!("LENS ON THE REAL SCREEN: the code is at {:?}, the first word at {:?}", found.codes[0].area, found.words[0]);
        assert!(found.codes[0].area.x > 0.4 && found.words[0].area.x < 0.1, "the code was drawn on the right, the text on the left");
        assert!(l.with(|h| h.links.contains("https://example.com/from-the-screen")).unwrap(), "it may be opened");
    }
}
