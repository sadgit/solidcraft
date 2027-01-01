//! Cut areas in the Section Analysis window (#34014): the area and perimeter where the window's
//! plane cuts each visible body, and the total.
//!
//! The numbers are `inspect.section.measure`'s, on the exact faces. It runs on a copy of the
//! session beside the window's thread, only while the list is open, and only once the plane has
//! stood still for a moment: dragging it measures nothing. Until the answer for the plane on show
//! is in, the rows say they are updating and never show the numbers of another plane.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use solidcraft_engine::doc::progress::Progress;
use solidcraft_engine::{SectionPlane, Sel};
use solidcraft_ui_intent::form::{Accessory, Content, Field, Readout};

use crate::SolveApp;
use crate::dialogs::tool_body::{ToolBody, render};
use crate::dialogs::{Dialog, Kind, section_box, section_cut_shown};
use crate::kept_measurements::Design;

/// How long the plane and the design stand still before they are measured.
const STILL: Duration = Duration::from_millis(150);

/// What was measured: the plane, and the design with its parts where they showed. The session's
/// revision goes with hiding a body, which leaves the design as it is.
#[derive(Clone, PartialEq)]
struct Cut {
    plane: SectionPlane,
    design: Design,
    revision: u64,
}

/// What the list reads of the command's answer.
#[derive(Deserialize)]
struct Answer {
    area_mm2: f64,
    bodies: Vec<Measure>,
    unmeasured: Vec<Unmeasured>,
}

#[derive(Deserialize)]
struct Measure {
    body: String,
    area_mm2: f64,
    perimeter_mm: f64,
}

#[derive(Deserialize)]
struct Unmeasured {
    body: String,
    reason: String,
}

/// The areas as they were measured last, and the measuring that runs.
#[derive(Default)]
pub(crate) struct Areas {
    measured: Option<Measured>,
    job: Option<Job>,
    /// The cut on show, and since when.
    still: Option<(Cut, web_time::Instant)>,
    /// The body whose row was clicked, lit in the view.
    chosen: Option<String>,
    /// A test holds this to keep a measuring from ending.
    #[cfg(test)]
    held: Arc<std::sync::Mutex<()>>,
}

struct Measured {
    cut: Cut,
    answer: Result<Answer, String>,
}

/// A measuring beside the window. Dropped, it stops at its next check.
struct Job {
    cut: Cut,
    progress: Arc<Progress>,
    reply: Receiver<Result<Answer, String>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

/// The body picked in the list, for the view to light.
pub(crate) fn lit(app: &SolveApp) -> Option<Sel> {
    app.dialog.as_ref().filter(|d| matches!(d.kind, Kind::Section { .. }))?;
    app.section_areas.chosen.clone().map(|name| Sel::Body { name })
}

/// Each frame: once Section Analysis is closed or folded up, nobody waits for its numbers.
pub(crate) fn tick(app: &mut SolveApp) {
    if !app.dialog.as_ref().is_some_and(|d| matches!(d.kind, Kind::Section { .. }) && !d.collapsed) {
        close(app);
    }
}

/// Stop measuring and light nothing. What was measured stays, for opening the list again.
fn close(app: &mut SolveApp) {
    let areas = &mut app.section_areas;
    (areas.job, areas.still, areas.chosen) = (None, None, None);
}

/// Take a measuring that is in, and measure `cut` unless that is done or running. Whether the
/// numbers for it are still to come.
fn measure(app: &mut SolveApp, cut: &Cut) -> bool {
    let areas = &mut app.section_areas;
    if areas.still.as_ref().is_none_or(|(at, _)| at != cut) {
        areas.still = Some((cut.clone(), web_time::Instant::now()));
    }
    if let Some(job) = &areas.job {
        let reply = match job.reply.try_recv() {
            Err(TryRecvError::Empty) => {
                // One measuring at a time: the next one starts once this one has stopped.
                if job.cut != *cut {
                    job.progress.cancel();
                }
                return true;
            }
            Err(TryRecvError::Disconnected) => Err(tr!("section.areas_failed").to_owned()),
            Ok(reply) => reply,
        };
        if job.cut == *cut && !job.progress.is_cancelled() {
            areas.measured = Some(Measured { cut: cut.clone(), answer: reply });
        }
        areas.job = None;
    }
    if areas.measured.as_ref().is_some_and(|m| m.cut == *cut) {
        return false;
    }
    let still = areas.still.as_ref().is_some_and(|(_, since)| since.elapsed() >= STILL);
    // A change still computing: the design it gives is the one to measure.
    if still && app.deferred.is_none() {
        start(app, cut.clone());
    }
    true
}

/// Measure on a copy of the session, off the window's thread (the web has no threads: here).
fn start(app: &mut SolveApp, cut: Cut) {
    const COMMAND: &str = "inspect.section.measure";
    let params = json!({"plane": {"origin": <[f64; 3]>::from(cut.plane.origin), "normal": <[f64; 3]>::from(cut.plane.normal)}});
    let mut copy = crate::control_job::copy_session_for_read(&app.session, COMMAND, &params);
    let progress = Arc::new(Progress::default());
    let watched = progress.clone();
    let (tx, reply) = std::sync::mpsc::channel();
    #[cfg(test)]
    let held = app.section_areas.held.clone();
    let measure = move || {
        let answer = solidcraft_engine::doc::progress::watch(watched, || copy.execute(COMMAND, &params));
        #[cfg(test)]
        drop(held.lock());
        let answer = answer.map_err(|e| crate::friendly_error(COMMAND, &e.to_string()));
        let _ = tx.send(answer.and_then(|v: Value| serde_json::from_value(v).map_err(|e| e.to_string())));
    };
    #[cfg(not(target_arch = "wasm32"))]
    let started = std::thread::Builder::new().name("section areas".into()).spawn(measure).is_ok();
    #[cfg(target_arch = "wasm32")]
    let started = {
        measure();
        true
    };
    if started {
        app.section_areas.job = Some(Job { cut, progress, reply });
    } else {
        app.section_areas.measured = Some(Measured { cut, answer: Err(tr!("section.areas_failed").to_owned()) });
    }
}

/// Why a body has no area, in the window's words where the command's reason is a known one.
fn reason(text: &str) -> String {
    if text.starts_with("mesh body:") {
        tr!("section.areas_mesh").to_owned()
    } else if text.starts_with("open body:") {
        tr!("section.areas_open").to_owned()
    } else {
        crate::i18n::tr_diagnostic(text)
    }
}

/// The list's rows with the body each stands for (none: the total). `updating`: the numbers are of
/// another plane, so none is shown.
fn readouts(app: &SolveApp, answer: &Answer, updating: bool) -> Vec<(Option<String>, Readout)> {
    let mut rows = Vec::new();
    let mut row = |body: Option<&str>, name: &str, area: Option<f64>, note: Option<String>| {
        let value = match area {
            _ if updating => tr!("measure.kept_updating").to_owned(),
            Some(area) => crate::prefs::show_mm(app, area, 2),
            None => tr!("measure.kept_unmeasured").to_owned(),
        };
        let readout = Readout {
            key: body.map_or_else(|| "areas_total".to_owned(), |body| format!("area_{body}")),
            name: name.to_owned(),
            copy_text: value.clone(),
            copy: !updating && area.is_some(),
            value,
            selected: body.map(|body| app.section_areas.chosen.as_deref() == Some(body)),
            note,
            ..Default::default()
        };
        rows.push((body.map(str::to_owned), readout));
    };
    // The total is first, so that a long list does not hide it.
    if !answer.bodies.is_empty() {
        let partial = (!answer.unmeasured.is_empty()).then(|| tr!("section.areas_partial").to_owned());
        row(None, tr!("section.areas_total"), Some(answer.area_mm2), partial);
    }
    for b in &answer.bodies {
        // Updating keeps the line, so that the rows stay where they are while the plane moves.
        let perimeter = if updating { "…".to_owned() } else { crate::prefs::show_mm(app, b.perimeter_mm, 1) };
        let perimeter = tr!("section.areas_perimeter", value = &perimeter);
        row(Some(&b.body), &b.body, Some(b.area_mm2), Some(perimeter));
    }
    for u in &answer.unmeasured {
        row(Some(&u.body), &u.body, None, Some(reason(&u.reason)));
    }
    rows
}

/// The Cut areas list, folded away at first. Nothing for a box, which has six planes.
pub(crate) fn rows(app: &mut SolveApp, d: &Dialog, host: &mut impl ToolBody) {
    if section_box::on(&d.kind) || !host.expanded("section_areas", tr!("section.areas_title"), false) {
        close(app);
        return;
    }
    // None is picked yet, or the distance can't be read as it is being typed.
    let Some(plane) = section_cut_shown(app, d) else {
        (app.section_areas.job, app.section_areas.still) = (None, None);
        render(host, [Field::content("section_areas_no_plane", Content::Note(tr!("section.areas_no_plane")))]);
        return;
    };
    let cut = Cut { plane, design: Design::shown(&app.session), revision: app.session.revision };
    let updating = measure(app, &cut);
    if updating {
        host.request_frame_after(Duration::from_millis(30));
    }
    let listed = match app.section_areas.measured.as_ref().map(|m| &m.answer) {
        Some(Ok(answer)) => readouts(app, answer, updating),
        Some(Err(e)) if !updating => {
            render(host, [Field::content("section_areas_error", Content::Error(e))]);
            return;
        }
        _ => Vec::new(),
    };
    if listed.is_empty() {
        let text = if updating { tr!("measure.kept_updating") } else { tr!("section.areas_none") };
        render(host, [Field::content("section_areas_empty", Content::Note(text))]);
        return;
    }
    let (bodies, rows): (Vec<_>, Vec<_>) = listed.into_iter().unzip();
    let (mut clicked, mut hovered, mut acted) = (None, None, None);
    render(
        host,
        [Field::accessory(
            "section_area_rows",
            Accessory::Readouts {
                namespace: "section_area",
                value_label: Some(solidcraft_ui_text::tr_label("Area")),
                secondary_label: None,
                wrapped: false,
                rows,
                chosen: &mut clicked,
                hovered: &mut hovered,
                acted: &mut acted,
            },
        )],
    );
    if let Some(body) = clicked.and_then(|i| bodies.into_iter().nth(i)).flatten() {
        let chosen = &mut app.section_areas.chosen;
        *chosen = Some(body).filter(|body| chosen.as_ref() != Some(body));
        // The view was painted before the list.
        host.request_repaint();
    }
    // What the numbers are of, where the view shows something else cut.
    if matches!(&d.kind, Kind::Section { slice: true, .. }) {
        render(host, [Field::hint("section_areas_slice", tr!("section.areas_slice"))]);
    }
    if crate::viewport::section_preview(app, d).len() > 1 {
        render(host, [Field::hint("section_areas_planes", tr!("section.areas_planes"))]);
    }
}

/// Draw frames until the plane on show is measured.
#[cfg(test)]
pub(crate) fn settle(h: &mut crate::scenario::Harness) {
    h.frames(2);
    let start = web_time::Instant::now();
    while h.app.section_areas.job.is_some()
        || h.app.section_areas.measured.as_ref().map(|m| &m.cut) != h.app.section_areas.still.as_ref().map(|s| &s.0)
    {
        assert!(start.elapsed() < Duration::from_secs(60), "the areas are never measured");
        std::thread::sleep(Duration::from_millis(5));
        h.frames(1);
    }
    h.frames(1);
}

/// Keep every measuring from ending until the returned lock is dropped.
#[cfg(test)]
pub(crate) fn hold(h: &crate::scenario::Harness) -> Arc<std::sync::Mutex<()>> {
    h.app.section_areas.held.clone()
}

/// Whether a measuring runs.
#[cfg(test)]
pub(crate) fn measuring(h: &crate::scenario::Harness) -> bool {
    h.app.section_areas.job.is_some()
}
