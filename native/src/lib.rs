//! BlindRadio's engine for Android: `blindradio-core` behind two JNI calls.
//!
//! Kotlin owns the screen; Rust owns playback, the library and the directories.
//! Every call is `call(op, json) -> json`, with UTF-8 byte arrays both ways so
//! station names never pass through JNI's modified UTF-8. All calls come from
//! the Android main thread: the core's audio output may not change threads.
//!
//! `lists.rs` holds the library operations (lists, folders, moves, import, export).

mod lists;

use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use blindradio_core::Engine;
use blindradio_core::import;
use blindradio_core::library::{Folder, Library, StationDest};
use blindradio_core::output::{DeviceEvent, MixerCmd, Output, output_devices};
use blindradio_core::receiver::{self, Change, Kind, SQUELCH, State, TONES};
use blindradio_core::record::WavSave;
use blindradio_core::schedule::{Repeat, ScheduledRecording};
use blindradio_core::segments::{Jump, Which};
use blindradio_core::settings::{ChannelMode, EqPreset, EqSettings, MAX_SPEED, MIN_SPEED, Settings, StationEq};
use blindradio_core::sleep::SleepTimer;
use blindradio_core::sources::{Endpoints, Node, SearchQuery, Sort, SortField, Sources};
use blindradio_core::station::{Source, Station};
use blindradio_core::{store, sync};
use blindradio_core::tuner::{LiveFactory, Sink, Tuner, TunerEvent};
use crossbeam_channel::{Receiver, Sender};
use serde_json::{Value, json};

/// Same ids as the desktop app, so a copied settings file means the same list.
pub const FAVORITES: &str = "favorites";
pub const ALL: &str = "all-playlists";
pub const RECENT: &str = "recent";
const DEVICE_POLL: Duration = Duration::from_secs(2);
/// A Radio Browser play counts once it has sounded this long (its rules).
const PLAY_COUNTS: Duration = Duration::from_secs(10);
/// The SerrebiRadio list is asked about this often; it downloads only when it changed.
const STARTER_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const STARTER_FIRST: Duration = Duration::from_secs(10);
const VOLUME_MAX_POINTS: i32 = 200;
/// Decoded time-shift costs about 11 MB a minute: a TV has 2 GB in all.
const ANDROID_SHIFT_MINUTES: u32 = 5;

/// Sorts offered in Search and Browse, with their labels.
pub const SORTS: [SortField; 9] = [
	SortField::Default,
	SortField::Name,
	SortField::Votes,
	SortField::ClickCount,
	SortField::ClickTrend,
	SortField::Bitrate,
	SortField::Country,
	SortField::Language,
	SortField::Random,
];

pub const PRESETS: [EqPreset; 26] = [
	EqPreset::Flat,
	EqPreset::BassBoost,
	EqPreset::TrebleBoost,
	EqPreset::BassAndTreble,
	EqPreset::Loudness,
	EqPreset::Classical,
	EqPreset::Club,
	EqPreset::Dance,
	EqPreset::FullBass,
	EqPreset::FullBassTreble,
	EqPreset::FullTreble,
	EqPreset::LargeHall,
	EqPreset::Live,
	EqPreset::Party,
	EqPreset::Pop,
	EqPreset::Reggae,
	EqPreset::Rock,
	EqPreset::Ska,
	EqPreset::Soft,
	EqPreset::SoftRock,
	EqPreset::Techno,
	EqPreset::Voice,
	EqPreset::Warm,
	EqPreset::Clarity,
	EqPreset::LaptopSpeakers,
	EqPreset::Custom,
];

struct Shared(Rc<RefCell<Output>>);

impl Sink for Shared {
	fn send(&self, cmd: MixerCmd) {
		self.0.borrow().send(cmd);
	}
}

/// A receiver still reports the old frequency this long after a step: step on from what was asked.
const TUNE_SETTLES: Duration = Duration::from_millis(2500);
/// Tune receiver says the frequency itself: its title, which follows the sound, stays quiet.
const TUNE_QUIET: Duration = Duration::from_secs(8);

/// Work finished on the network runtime, handed back to the main thread by `poll`.
/// One folder's directory read: where it is filed, where it came from, what came back.
pub(crate) type FolderRead = (StationDest, String, blindradio_core::Result<(Vec<Station>, Vec<Folder>)>);

pub(crate) enum Done {
	/// The SerrebiRadio list, None when unchanged since its ETag; true for the quiet check.
	Starter(blindradio_core::Result<Option<(String, Option<String>)>>, bool),
	Out(Value),
	/// A Browse folder read for Add folder to list: where it goes, the folder, its tree.
	Filed(StationDest, Folder, blindradio_core::Result<(Vec<Station>, Vec<Folder>)>),
	/// Update from Directory reads, and the folder name when only one.
	Updated(Vec<FolderRead>, Option<String>),
}

pub struct Core {
	data: PathBuf,
	settings: Settings,
	library: Library,
	sources: Arc<Sources>,
	output: Rc<RefCell<Output>>,
	tuner: Tuner<LiveFactory, Shared>,
	rendered: Receiver<(u64, Instant)>,
	events: Receiver<TunerEvent>,
	done_tx: Sender<Done>,
	done_rx: Receiver<Done>,
	scan_task: Option<tokio::task::JoinHandle<()>>,
	search_task: Option<tokio::task::JoinHandle<()>>,
	/// The stations of the list on screen, for dial tuning by index.
	dial: Vec<Station>,
	song: Option<String>,
	/// The title at the playhead last poll: a change splits a song recording.
	heard: Option<String>,
	/// What Play/Pause plays after a stop.
	remembered: Option<Station>,
	/// Stations played this session, oldest first, for Previous and Next Station.
	played: Vec<Station>,
	played_at: Option<usize>,
	/// Previous/Next Station is playing one from `played`: not a new entry.
	stepping: bool,
	/// The station sounding now, and since when: drives the status line and play reports.
	playing_since: Option<(String, Instant)>,
	reported: bool,
	sleep: SleepTimer,
	/// Scheduled entries already started: (entry id, occurrence).
	sched_fired: HashSet<(String, u64)>,
	sched_active: Option<(String, u64)>,
	last_sched_poll: Instant,
	/// When to ask whether the SerrebiRadio list changed.
	starter_due: Instant,
	/// The web receiver last tuned from here: station address, Hz, when.
	tuned: Option<(String, u64, Instant)>,
	/// What the mixer was last told, so a dial move sends nothing new.
	heard_eq: EqSettings,
	heard_channels: ChannelMode,
	last_device_poll: Instant,
	/// The output is pulling from the device (paused while nothing plays).
	output_on: bool,
	// Dropped last: the tuner's streams run on its runtime.
	engine: Engine,
}

fn unix_now() -> u64 {
	SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `3:20` under an hour, `1:02:33` over it.
pub fn fmt_dur(seconds: f32) -> String {
	let total = seconds.max(0.0) as u64;
	if total >= 3600 {
		format!("{}:{:02}:{:02}", total / 3600, total % 3600 / 60, total % 60)
	} else {
		format!("{}:{:02}", total / 60, total % 60)
	}
}

/// A station's own equalizer choice over the global one (desktop `with_own`).
pub fn eq_for(settings: &Settings, station_id: &str) -> EqSettings {
	let mut eq = settings.eq.clone();
	match settings.station_overrides.get(station_id).and_then(|o| o.eq.as_ref()) {
		None => {}
		Some(StationEq::Off) => eq.enabled = false,
		Some(StationEq::Preset(p)) => {
			apply_preset(&mut eq, *p);
			eq.enabled = true;
		}
		Some(StationEq::Saved(name)) => {
			if let Some(saved) = settings.eq.saved.iter().find(|s| &s.name == name) {
				eq.bands = saved.bands;
				eq.preamp_db = saved.preamp_db;
				eq.preamp_enabled = saved.preamp_enabled;
				eq.enabled = true;
			}
		}
	}
	eq
}

pub fn apply_preset(eq: &mut EqSettings, preset: EqPreset) {
	eq.preset = preset;
	eq.saved_name = None;
	if preset == EqPreset::Custom {
		eq.bands = eq.custom_bands;
		eq.preamp_db = eq.custom_preamp_db;
		eq.preamp_enabled = eq.custom_preamp_enabled;
	} else if let Some(bands) = preset.bands() {
		eq.bands = bands;
		eq.preamp_db = preset.preamp_db();
	}
}

impl Core {
	pub fn new(data: &Path) -> blindradio_core::Result<Core> {
		let _ = std::fs::create_dir_all(data);
		let first_run = store::first_run(data);
		let mut settings = Settings::load(data);
		if !data.join(store::SETTINGS_FILE).exists() {
			settings.timeshift.minutes = ANDROID_SHIFT_MINUTES;
		}
		let library = Library::load(data);
		settings.buffers.apply();
		let output = Output::start(None)?;
		output.send(MixerCmd::Volume(settings.volume));
		output.send(MixerCmd::Mute(settings.muted));
		output.send(MixerCmd::Eq(settings.eq.clone()));
		output.send(MixerCmd::Hiss(settings.fm_sound));
		output.send(MixerCmd::Speed { speed: settings.speed, keep_pitch: settings.keep_pitch });
		let engine = Engine::new(&data.join(store::RESOLVE_FILE), output.sample_rate)?;
		let rendered = output.rendered().clone();
		let output = Rc::new(RefCell::new(output));
		let (tx, events) = crossbeam_channel::unbounded();
		let (done_tx, done_rx) = crossbeam_channel::unbounded();
		let sources = Sources::new(engine.ctx.client.clone(), Endpoints::default());
		sources.set_disabled(settings.disabled_sources.clone());
		sources.set_cache_dir(data.to_path_buf());
		let mut tuner = Tuner::new(LiveFactory(engine.ctx.clone()), Shared(output.clone()), tx);
		tuner.set_settings(Arc::new(parking_lot::Mutex::new(settings.clone())));
		let core = Core {
			data: data.to_path_buf(),
			remembered: settings.last_station.clone(),
			heard_eq: settings.eq.clone(),
			heard_channels: ChannelMode::Stereo,
			settings,
			library,
			sources: Arc::new(sources),
			output,
			tuner,
			rendered,
			events,
			done_tx,
			done_rx,
			scan_task: None,
			search_task: None,
			dial: Vec::new(),
			song: None,
			heard: None,
			played: Vec::new(),
			played_at: None,
			stepping: false,
			playing_since: None,
			reported: false,
			sleep: SleepTimer::default(),
			sched_fired: HashSet::new(),
			sched_active: None,
			last_sched_poll: Instant::now(),
			starter_due: Instant::now() + STARTER_FIRST,
			tuned: None,
			last_device_poll: Instant::now(),
			output_on: true,
			engine,
		};
		if first_run {
			core.get_starter();
		}
		Ok(core)
	}

	pub(crate) fn spawn<F>(&self, work: F)
	where
		F: Future<Output = Done> + Send + 'static,
	{
		let tx = self.done_tx.clone();
		self.engine.ctx.rt.spawn(async move {
			let _ = tx.send(work.await);
		});
	}

	fn cancel_scan(&mut self) {
		if let Some(task) = self.scan_task.take() {
			task.abort();
		}
	}

	fn get_starter(&self) {
		let client = self.engine.ctx.client.clone();
		self.spawn(async move { Done::Starter(import::fetch_starter_if_changed(&client, None).await, false) });
	}

	/// Downloads the SerrebiRadio list only when it changed, and adds its new stations.
	/// A deleted SerrebiRadio list stays deleted.
	fn refresh_starter(&self) {
		if !self.library.collections.iter().any(|c| c.name.eq_ignore_ascii_case(import::STARTER_COLLECTION)) {
			return;
		}
		let (client, tag) = (self.engine.ctx.client.clone(), self.settings.starter_etag.clone());
		self.spawn(async move { Done::Starter(import::fetch_starter_if_changed(&client, tag.as_deref()).await, true) });
	}

	fn save_library(&self) {
		let _ = self.library.save(&self.data);
	}

	/// Saved, and handed to the tuner (time-shift, recording, recognition, scrobbling).
	fn save_settings(&mut self) {
		let _ = self.settings.save(&self.data);
		self.tuner
			.set_settings(Arc::new(parking_lot::Mutex::new(self.settings.clone())));
	}

	fn mixer(&self, cmd: MixerCmd) {
		self.output.borrow().send(cmd);
	}

	/// The mixer takes the EQ and channels the playing station plays through.
	fn refresh_sound(&mut self) {
		let id = self.tuner.playing().map_or(String::new(), |p| p.id.clone());
		let eq = eq_for(&self.settings, &id);
		if eq != self.heard_eq {
			self.heard_eq = eq.clone();
			self.mixer(MixerCmd::Eq(eq));
		}
		let ch = self.settings.channels_for(&id);
		if ch != self.heard_channels {
			self.heard_channels = ch;
			self.mixer(MixerCmd::Channels(ch));
		}
	}

	/// Everything a settings change can touch, after it is saved.
	fn apply_settings(&mut self) {
		let b = self.settings.buffers;
		b.apply();
		self.mixer(MixerCmd::Buffers { start_ms: b.start_ms, refill_limit_ms: b.refill_limit_seconds * 1000 });
		self.mixer(MixerCmd::Hiss(self.settings.fm_sound));
		self.mixer(MixerCmd::Speed { speed: self.settings.speed, keep_pitch: self.settings.keep_pitch });
		self.mixer(MixerCmd::Mute(self.settings.muted));
		self.mixer(MixerCmd::Volume(self.settings.volume));
		self.sources.set_disabled(self.settings.disabled_sources.clone());
		// Sent whatever the mixer had: Settings may have changed either.
		let id = self.tuner.playing().map_or(String::new(), |p| p.id.clone());
		self.heard_eq = eq_for(&self.settings, &id);
		self.mixer(MixerCmd::Eq(self.heard_eq.clone()));
		self.heard_channels = self.settings.channels_for(&id);
		self.mixer(MixerCmd::Channels(self.heard_channels));
	}

	fn volume_points(&self) -> i32 {
		(self.settings.volume * 100.0).round() as i32
	}

	/// The level set while a station plays is that station's, applied again when it starts.
	fn set_volume(&mut self, points: i32) {
		self.settings.volume = points.clamp(0, VOLUME_MAX_POINTS) as f32 / 100.0;
		self.mixer(MixerCmd::Volume(self.settings.volume));
		// Changing the volume means the listener wants to hear it: a muted app unmutes.
		if self.settings.muted {
			self.settings.muted = false;
			self.mixer(MixerCmd::Mute(false));
		}
		if let Some(id) = self.tuner.playing().map(|p| p.id.clone()) {
			self.settings.station_overrides.entry(id).or_default().volume = Some(self.settings.volume);
		}
		self.save_settings();
	}

	/// Landing on a station with a remembered volume makes it the current volume.
	fn apply_station_volume(&mut self, station: &Station) {
		let v = self.settings.volume_for(&station.id);
		if (v - self.settings.volume).abs() > f32::EPSILON {
			self.settings.volume = v;
			self.mixer(MixerCmd::Volume(v));
		}
	}

	/// The web receiver that is playing.
	fn receiver(&self) -> Result<(Station, State), String> {
		let st = self.tuner.playing().ok_or("No radio receiver is playing")?;
		let state = receiver::state(&st.url)
			.ok_or_else(|| if receiver::is_known(&st.url) { "Receiver not connected" } else { "No radio receiver is playing" })?;
		if state.hz == 0 {
			return Err("Receiver still connecting".into());
		}
		Ok((st.clone(), state))
	}

	/// `{"text": "98.5"}`, `{"up": true, "by": 5000}` (no `by`: the usual step) or `{"mode": "usb"}`.
	fn tune_receiver(&mut self, arg: &Value) -> Result<String, String> {
		let (st, mut state) = self.receiver()?;
		if !state.tunable {
			return Err(format!("This receiver does not let listeners tune. {}", state.summary()));
		}
		let from = match &self.tuned {
			Some((url, hz, at)) if *url == st.url && (state.waiting || at.elapsed() < TUNE_SETTLES) => *hz,
			_ => state.hz,
		};
		let hz = if let Some(text) = arg["text"].as_str() {
			state.parse(text).ok_or_else(|| {
				format!("Enter a frequency within {}", state.range())
			})?
		} else if let Some(up) = arg["up"].as_bool() {
			state.step(from, arg["by"].as_u64(), up)
		} else {
			from
		};
		let mode = arg["mode"].as_str();
		if !receiver::tune(&st.url, hz, mode) {
			return Err("Receiver not connected".into());
		}
		self.tuned = Some((st.url, hz, Instant::now()));
		state.hz = hz;
		state.mode = state.kind.modes().iter().find(|m| Some(m.id) == mode).or(state.mode);
		Ok(state.describe())
	}

	/// `{"width": "2.4"}` in kHz (blank: automatic), `{"squelch": -80}` or null, `{"decoder": "rtty170"}`
	/// or null, `{"tone": "1000"}` or `{"mono": true}`.
	fn change_receiver(&mut self, arg: &Value) -> Result<(), String> {
		let (st, state) = self.receiver()?;
		let (name, value) = arg.as_object().and_then(|o| o.iter().next()).ok_or("change")?;
		let text = value.as_str().map(str::trim).filter(|t| !t.is_empty());
		let change = match name.as_str() {
			"width" => Change::Width(match text {
				Some(text) => Some(state.parse_width(text).ok_or("Enter a filter width from 0.05 kHz, or leave it blank for automatic")?),
				None => None,
			}),
			"squelch" => Change::Squelch(value.as_i64().and_then(|v| i32::try_from(v).ok()).filter(|v| SQUELCH.contains(v))),
			"decoder" => Change::Decoder(state.decoders.iter().find(|d| Some(d.id) == text).copied()),
			"tone" => Change::Tone(
				text.and_then(|t| t.parse().ok())
					.filter(|t| TONES.contains(t))
					.ok_or_else(|| format!("Enter a tone from {} - {} Hz", TONES.start(), TONES.end()))?,
			),
			"mono" => Change::Mono(value.as_bool().unwrap_or_default()),
			_ => return Err("change".into()),
		};
		receiver::change(&st.url, change).then_some(()).ok_or_else(|| "Receiver not connected".into())
	}

	/// A title that only repeats what Tune receiver just said.
	fn said_by_tuning(&self, title: &str) -> bool {
		self.tuned.as_ref().is_some_and(|(url, _, at)| {
			at.elapsed() < TUNE_QUIET && receiver::state(url).is_some_and(|r| r.is_frequency(title))
		})
	}

	fn status_line(&self) -> String {
		let Some(st) = self.tuner.playing() else {
			return "Stopped".into();
		};
		let mut line = st.name.clone();
		if let Some(song) = self.tuner.heard_title().or_else(|| self.song.clone()) {
			line = format!("{line} - {song}");
		}
		let mut tail = Vec::new();
		if let Some((_, since)) = &self.playing_since {
			tail.push(fmt_dur(since.elapsed().as_secs_f32()));
		}
		if let Some((buffer, status)) = self.tuner.shift() {
			if status.paused.load(Ordering::Relaxed) {
				tail.push("paused".into());
			}
			let behind = status.behind_seconds(&buffer);
			if behind >= 1.0 {
				tail.push(format!("{} behind live", fmt_dur(behind)));
			}
		}
		if self.tuner.is_recording() {
			tail.push(if self.tuner.recording_paused() { "recording paused" } else { "recording" }.into());
		}
		if let Some(f) = self.tuner.format() {
			let ch = match f.channels {
				1 => "mono".to_string(),
				2 => "stereo".to_string(),
				n => format!("{n} channels"),
			};
			let khz = f.sample_rate as f32 / 1000.0;
			tail.push(match f.bitrate_kbps {
				Some(k) => format!("{}, {k} kbps, {khz} kHz, {ch}", f.codec),
				None => format!("{}, {khz} kHz, {ch}", f.codec),
			});
		}
		if let Some(left) = self.sleep.remaining(Instant::now()) {
			tail.push(format!("sleep in {}", fmt_dur(left.as_secs_f32())));
		}
		if tail.is_empty() { line } else { format!("{line}, {}", tail.join(", ")) }
	}

	fn details(&self, s: &Station) -> String {
		let d = &s.details;
		let mut lines = vec![s.name.clone()];
		let mut add = |label: &str, v: Option<String>| {
			if let Some(v) = v.filter(|v| !v.is_empty()) {
				lines.push(format!("{label}: {v}"));
			}
		};
		add("Info", s.info.clone());
		add("Slogan", d.slogan.clone());
		add("Genre", d.genre.clone());
		add("Country", d.country.clone());
		add("Location", d.location.clone());
		add("Language", d.language.clone());
		add("Call sign", d.call_sign.clone());
		let playing_here = self.tuner.playing().is_some_and(|p| p.id == s.id);
		match self.tuner.format().filter(|_| playing_here) {
			Some(f) => add(
				"Format",
				Some(match f.bitrate_kbps {
					Some(k) => format!("{} {k}k, {} Hz, {} channels", f.codec, f.sample_rate, f.channels),
					None => format!("{}, {} Hz, {} channels", f.codec, f.sample_rate, f.channels),
				}),
			),
			None => add(
				"Format",
				d.codec.clone().map(|c| match d.bitrate_kbps {
					Some(k) => format!("{c} {k}k"),
					None => c,
				}),
			),
		}
		if playing_here {
			add("Now playing", self.tuner.heard_title().or_else(|| self.song.clone()));
		}
		add("Unavailable", d.unavailable.clone());
		add("Homepage", d.homepage.clone());
		add("Source", Some(s.source.label().to_string()));
		add("Address", Some(s.url.clone()));
		lines.join("\n")
	}

	fn play(&mut self, st: &Station) {
		self.song = None;
		self.remembered = Some(st.clone());
		self.apply_station_volume(st);
		self.tuner.play(st, Instant::now());
		self.refresh_sound();
	}

	/// The current station with its saved address, which repair can change during playback.
	fn remembered_playing(&self) -> Option<Station> {
		let playing = self.tuner.playing()?;
		Some(self.remembered.as_ref().filter(|s| s.id == playing.id).unwrap_or(playing).clone())
	}

	fn stop(&mut self) -> Option<String> {
		if let Some(playing) = self.remembered_playing() {
			self.remembered = Some(playing);
		}
		let saved = self.finish_recording();
		self.song = None;
		self.playing_since = None;
		self.tuner.stop();
		saved
	}

	/// Ends the recording, if any: what to say about it.
	fn finish_recording(&mut self) -> Option<String> {
		match self.tuner.stop_recording()? {
			Ok(path) => Some(format!("Recording saved: {}", path.display())),
			Err(e) => Some(e.to_string()),
		}
	}

	/// Pause holds the stream in the time-shift buffer; without one it stops.
	fn play_pause(&mut self, out: &mut Vec<Value>) {
		if self.tuner.playing().is_some()
			&& let Some((_, status)) = self.tuner.shift()
		{
			let paused = status.paused.load(Ordering::Relaxed);
			self.tuner.shift_pause(!paused);
			self.say_status(out, if paused { "Resumed" } else { "Paused" });
			return;
		}
		if self.tuner.playing().is_some() {
			if let Some(t) = self.stop() {
				say(out, t);
			}
		} else if let Some(st) = self.remembered.clone() {
			self.play(&st);
		} else {
			say(out, "Nothing to play".into());
		}
	}

	fn say_status(&self, out: &mut Vec<Value>, text: &str) {
		if self.settings.announce_status {
			say(out, text.into());
		}
	}

	fn behind_text(behind: f32) -> String {
		if behind >= 1.0 { format!("{} behind live", fmt_dur(behind)) } else { "Live".into() }
	}

	fn seek(&mut self, out: &mut Vec<Value>, direction: i32) {
		let Some((buffer, status)) = self.tuner.shift() else {
			return say(out, "No time-shift buffer".into());
		};
		let step = i32::try_from(self.settings.timeshift.seek_step_seconds).unwrap_or(15);
		let before = status.behind_seconds(&buffer);
		let depth = self.tuner.buffer_depth_seconds();
		self.tuner.shift_seek(direction * step);
		let after = (before - (direction * step) as f32).clamp(0.0, depth.max(0.0));
		self.say_status(out, &Core::behind_text(after));
	}

	fn segment_jump(&mut self, out: &mut Vec<Value>, forward: bool) {
		match self.tuner.segment_jump(forward) {
			Jump::To(segment) => {
				let behind = self.tuner.live_ms().map_or(0, |l| l.saturating_sub(segment.start_ms));
				say(out, format!("{} - {}", segment.title, Core::behind_text(behind as f32 / 1000.0)));
			}
			Jump::Live => {
				self.tuner.shift_live();
				say(out, "Live".into());
			}
			Jump::Nowhere if self.tuner.segments().is_empty() => say(out, "No songs in the buffer".into()),
			Jump::Nowhere if forward => say(out, "No next song".into()),
			Jump::Nowhere => say(out, "No previous song".into()),
		}
	}

	fn played_step(&mut self, out: &mut Vec<Value>, delta: i32) {
		let next = self.played_at.map_or(-1, |at| at as i32 + delta);
		if next < 0 || next as usize >= self.played.len() {
			return say(out, (if delta < 0 { "No earlier station" } else { "No later station" }).into());
		}
		self.played_at = Some(next as usize);
		let st = self.played[next as usize].clone();
		self.stepping = true;
		self.play(&st);
	}

	fn record(&mut self, out: &mut Vec<Value>) {
		if self.tuner.is_recording() {
			if let Some(t) = self.finish_recording() {
				say(out, t);
			}
			return;
		}
		if self.tuner.playing().is_none() {
			return say(out, "Nothing to record".into());
		}
		let song = self.tuner.heard_title().or_else(|| self.song.clone());
		match self.tuner.start_recording(song.as_deref()) {
			Ok(_) => say(out, "Recording".into()),
			Err(e) => say(out, e.to_string()),
		}
	}

	fn record_dir(&self) -> PathBuf {
		self.settings
			.recording
			.dir
			.as_deref()
			.map(PathBuf::from)
			.unwrap_or_else(|| self.data.join("recordings"))
	}

	/// The whole time-shift buffer to a WAV in the recordings folder, in 30-second pieces.
	fn save_buffer(&self) -> Result<PathBuf, String> {
		let station = self.tuner.playing().ok_or("No buffer")?;
		let (buffer, _) = self.tuner.shift().ok_or("No buffer")?;
		if buffer.buffered_seconds() < 1.0 {
			return Err("No buffer".into());
		}
		let mut save = WavSave::create(&self.record_dir(), &station.name, buffer.rate()).map_err(|e| e.to_string())?;
		let (start, edge) = (buffer.start(), buffer.live_edge());
		let chunk = u64::from(buffer.rate()) * 30;
		let mut at = start;
		let mut piece = vec![0.0f32; (chunk * 2) as usize];
		while at < edge {
			let n = buffer.read_at(at, &mut piece);
			if n == 0 {
				break;
			}
			save.write(&piece[..n]).map_err(|e| e.to_string())?;
			at += (n / 2) as u64;
		}
		save.finish().map_err(|e| e.to_string())
	}

	/// Song segments of the buffer to files, off the main thread.
	fn write_segments(&self, out: &mut Vec<Value>, which: Option<Which>) {
		let segments = match which {
			Some(w) => match self.tuner.segment(w) {
				Some(s) => vec![s],
				None => return say(out, "No such song in the buffer".into()),
			},
			None => self.tuner.segments(),
		};
		if segments.is_empty() {
			return say(out, "No songs in the buffer".into());
		}
		let Some(writer) = self.tuner.segment_writer() else {
			return say(out, "No songs in the buffer".into());
		};
		say(out, format!("Saving {} song{}", segments.len(), if segments.len() == 1 { "" } else { "s" }));
		self.spawn(async move {
			let done = tokio::task::spawn_blocking(move || writer.write(&segments).map_err(|e| e.to_string()))
				.await
				.map_err(|e| e.to_string())
				.and_then(|w| w);
			Done::Out(match done {
				Ok(paths) => json!({
					"k": "saved",
					"paths": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
					"text": format!("Saved {} song{}", paths.len(), if paths.len() == 1 { "" } else { "s" }),
				}),
				Err(e) => json!({ "k": "say", "text": e }),
			})
		});
	}

	/// The desktop's scheduled recordings and alarms, checked about once a second.
	fn check_schedules(&mut self, out: &mut Vec<Value>) {
		let now = unix_now();
		if let Some((id, occ)) = self.sched_active.clone() {
			let end = self.settings.schedules.iter().find(|e| e.id == id).map(|e| e.end_of(occ));
			if end.is_some_and(|e| now >= e) || !self.tuner.is_recording() {
				if let Some(t) = self.finish_recording() {
					saved_event(out, &t);
				}
				self.sched_active = None;
				self.once_done(&id);
			}
			return;
		}
		for entry in self.settings.schedules.clone() {
			if !entry.enabled {
				continue;
			}
			if entry.alarm {
				let Some(occ) = entry.alarm_due(now) else { continue };
				if !self.sched_fired.insert((entry.id.clone(), occ)) {
					continue;
				}
				say(out, format!("Alarm: {}", entry.station.name));
				self.play(&entry.station);
				self.once_done(&entry.id);
				continue;
			}
			let Some(occ) = entry.occurrence_at(now) else { continue };
			if now >= entry.end_of(occ) || !self.sched_fired.insert((entry.id.clone(), occ)) {
				continue;
			}
			if self.tuner.is_recording() {
				say(out, "Scheduled recording skipped: already recording".into());
				continue;
			}
			match self.tuner.start_background_recording(&entry.station) {
				Ok(_) => {
					say(out, format!("Scheduled recording started: {}", entry.station.name));
					self.sched_active = Some((entry.id.clone(), occ));
				}
				Err(e) => say(out, e.to_string()),
			}
			break;
		}
	}

	fn once_done(&mut self, id: &str) {
		if let Some(e) = self.settings.schedules.iter_mut().find(|e| e.id == id)
			&& e.repeat == Repeat::Once
		{
			e.enabled = false;
			self.save_settings();
		}
	}

	/// When the next schedule starts (or one is under way now), for Android's alarm.
	fn next_schedule(&self) -> Option<u64> {
		let now = unix_now();
		self.settings
			.schedules
			.iter()
			.filter(|e| e.enabled)
			.filter_map(|e| if e.occurrence_at(now).is_some() { Some(now) } else { e.next_after(now) })
			.min()
	}

	fn poll(&mut self) -> Value {
		let now = Instant::now();
		if now >= self.starter_due {
			self.starter_due = now + STARTER_EVERY;
			self.refresh_starter();
		}
		let rendered: Vec<_> = self.rendered.try_iter().collect();
		self.tuner.poll(now, &rendered);
		let mut out = Vec::new();
		while let Ok(ev) = self.events.try_recv() {
			let playing_id = self.tuner.playing().map(|p| p.id.clone());
			let here = |id: &str| playing_id.as_deref() == Some(id);
			match ev {
				TunerEvent::Playing { station_id } if here(&station_id) => {
					if let Some(st) = self.remembered_playing() {
						self.playing_since = Some((st.id.clone(), now));
						self.reported = false;
						if !std::mem::take(&mut self.stepping) {
							let cut = self.played_at.map_or(0, |a| a + 1);
							self.played.truncate(cut);
							if self.played.last().is_none_or(|l| l.id != st.id) {
								self.played.push(st.clone());
							}
							self.played_at = Some(self.played.len() - 1);
						}
						self.library.add_recent(&st);
						self.settings.last_station = Some(st);
						self.save_library();
						self.save_settings();
						self.say_status(&mut out, "Playing");
					}
					self.refresh_sound();
				}
				TunerEvent::Title { station_id, title, .. } if here(&station_id) => {
					if self.settings.announce_titles
						&& let Some(t) = &title
						&& self.song.as_ref() != Some(t)
						&& !self.said_by_tuning(t)
						&& self.tuner.shift().is_none_or(|(b, s)| s.behind_seconds(&b) < 1.0)
					{
						// Announce events cover settled dial titles; a plain song change is said here.
						out.push(json!({ "k": "title", "text": t }));
					}
					self.song = title;
				}
				TunerEvent::Announce(text) if self.settings.announce_titles && !self.said_by_tuning(&text) => {
					out.push(json!({ "k": "title", "text": text }))
				}
				TunerEvent::Failed { name, reason, station_id } => {
					if self.playing_since.as_ref().is_some_and(|(id, _)| *id == station_id) {
						self.playing_since = None;
					}
					say(&mut out, format!("Failed: {name}: {reason}"))
				}
				TunerEvent::Reconnecting { station_id } if here(&station_id) => {
					say(&mut out, "Connection lost. Reconnecting.".into())
				}
				TunerEvent::Reconnected { station_id } if here(&station_id) => say(&mut out, "Reconnected".into()),
				TunerEvent::RecordingFailed { .. } => say(&mut out, "Recording stream failed; file saved".into()),
				_ => {}
			}
		}
		// A song recording follows the audio heard: in the buffer that is the playhead's song.
		let heard = self.tuner.heard_title().or_else(|| self.song.clone());
		if heard != self.heard {
			if let Some(song) = &heard
				&& let Some(done) = self.tuner.split_recording(song)
			{
				match done {
					Ok(path) => saved_event(&mut out, &format!("Recording saved: {}", path.display())),
					Err(e) => say(&mut out, e.to_string()),
				}
			}
			self.heard = heard;
		}
		while let Ok(done) = self.done_rx.try_recv() {
			match done {
				Done::Out(v) => out.push(v),
				Done::Starter(Ok(Some((body, tag))), quiet) => {
					self.settings.starter_etag = tag;
					self.save_settings();
					let report = import::import_starter(&mut self.library, &body);
					self.save_library();
					if !quiet || report.added > 0 {
						out.push(json!({ "k": "lists" }));
					}
					if quiet && report.added > 0 {
						say(&mut out, format!("SerrebiRadio: {} new stations", report.added));
					}
				}
				Done::Starter(Ok(None), _) => {}
				Done::Starter(Err(e), false) => say(&mut out, format!("Starter list not loaded: {e}")),
				Done::Starter(Err(_), true) => {}
				Done::Filed(at, folder, got) => {
					let text = self.filed(at, folder, got);
					out.push(json!({ "k": "changed", "text": text }));
				}
				Done::Updated(done, one) => {
					let text = self.updated(done, one);
					out.push(json!({ "k": "changed", "text": text }));
				}
			}
		}
		// Radio Browser asks every app to report a play after a few seconds of sound.
		if !self.reported
			&& let Some((id, since)) = &self.playing_since
			&& now.duration_since(*since) >= PLAY_COUNTS
		{
			self.reported = true;
			let is_rb = self.tuner.playing().is_some_and(|p| p.source == Source::RadioBrowser);
			if self.settings.report_plays && is_rb {
				let (sources, id) = (self.sources.clone(), id.clone());
				self.engine.ctx.rt.spawn(async move {
					let _ = sources.report_play(&id).await;
				});
			}
		}
		if self.sleep.due(now) {
			self.stop();
			say(&mut out, "Sleep timer: stopped".into());
		}
		if now.duration_since(self.last_sched_poll) >= Duration::from_secs(1) {
			self.last_sched_poll = now;
			self.check_schedules(&mut out);
		}
		if now.duration_since(self.last_device_poll) >= DEVICE_POLL {
			self.last_device_poll = now;
			match self.output.borrow_mut().poll_devices(&output_devices) {
				Some(DeviceEvent::Lost) => say(&mut out, "Audio device lost".into()),
				Some(DeviceEvent::Back(name)) => say(&mut out, format!("Using {name}")),
				None => {}
			}
		}
		let rate = self.output.borrow_mut().rate_changed();
		if let Some(rate) = rate {
			let playing = self.remembered_playing();
			self.tuner.set_rate(rate);
			if let Some(st) = playing {
				self.tuner.play(&st, Instant::now());
			}
		}
		json!({
			"events": out,
			"playing": self.tuner.playing(),
			"line": self.status_line(),
			// Keeps the playback service (and its wake lock) up for a recording with nothing playing.
			"busy": self.tuner.is_recording() || self.sched_active.is_some(),
		})
	}

	pub fn call(&mut self, op: &str, arg: Value) -> Result<Value, String> {
		let reply = self.dispatch(op, arg);
		// Nothing playing: let the device sleep. Something tuned: pull again.
		let on = self.tuner.playing().is_some();
		if on != self.output_on && self.output.borrow().set_paused(!on) {
			self.output_on = on;
		}
		reply
	}

	fn dispatch(&mut self, op: &str, arg: Value) -> Result<Value, String> {
		let station = |v: &Value| serde_json::from_value::<Station>(v.clone()).map_err(|e| e.to_string());
		// Commands that only report: their messages, as poll events would be.
		let mut out = Vec::new();
		let said = |out: Vec<Value>| Value::Array(out);
		Ok(match op {
			"poll" => self.poll(),
			"status" => json!(self.status_line()),
			"dial" => {
				self.dial = serde_json::from_value(arg).map_err(|e| e.to_string())?;
				Value::Null
			}
			"focus" => {
				let i = arg.as_u64().ok_or("index")? as usize;
				if let Some(st) = self.dial.get(i).cloned() {
					if self.tuner.playing().is_none_or(|p| p.id != st.id) {
						self.song = None;
						if let Some(t) = self.finish_recording() {
							saved_event(&mut out, &t);
						}
					}
					self.remembered = Some(st.clone());
					self.apply_station_volume(&st);
					self.tuner.focus(&self.dial, i, Instant::now());
					self.refresh_sound();
				}
				said(out)
			}
			"play" => {
				let st = station(&arg)?;
				if self.tuner.playing().is_some_and(|p| p.id != st.id || p.url != st.url)
					&& let Some(t) = self.finish_recording()
				{
					saved_event(&mut out, &t);
				}
				self.play(&st);
				said(out)
			}
			"stop" => {
				if let Some(t) = self.stop() {
					saved_event(&mut out, &t);
				}
				said(out)
			}
			"toggle" => {
				self.play_pause(&mut out);
				said(out)
			}
			"seek" => {
				self.seek(&mut out, arg.as_i64().unwrap_or(-1).signum() as i32);
				said(out)
			}
			"seek_start" => {
				if self.tuner.shift().is_some() {
					let depth = self.tuner.buffer_depth_seconds();
					self.tuner.shift_start();
					self.say_status(&mut out, &Core::behind_text(depth));
				}
				said(out)
			}
			"live" => {
				self.tuner.shift_live();
				if self.tuner.shift().is_some() {
					self.say_status(&mut out, "Live");
				}
				said(out)
			}
			"segment" => {
				self.segment_jump(&mut out, arg.as_bool().unwrap_or(true));
				said(out)
			}
			"prev_station" => {
				self.played_step(&mut out, -1);
				said(out)
			}
			"next_station" => {
				self.played_step(&mut out, 1);
				said(out)
			}
			"volume" => {
				if let Some(delta) = arg["delta"].as_i64() {
					self.set_volume(self.volume_points() + delta as i32);
				} else if let Some(v) = arg["set"].as_i64() {
					self.set_volume(v as i32);
				}
				json!(self.volume_points())
			}
			"mute" => {
				self.settings.muted = !self.settings.muted;
				self.mixer(MixerCmd::Mute(self.settings.muted));
				self.save_settings();
				json!(self.settings.muted)
			}
			"muted" => json!(self.settings.muted),
			// Time-shift playback speed in steps of 0.01: faster catches up to live, slower falls behind.
			"speed" => {
				if let Some(delta) = arg["delta"].as_f64() {
					self.settings.speed += delta as f32;
				} else if let Some(v) = arg["set"].as_f64() {
					self.settings.speed = v as f32;
				}
				self.settings.speed = ((self.settings.speed * 100.0).round() / 100.0).clamp(MIN_SPEED, MAX_SPEED);
				self.mixer(MixerCmd::Speed { speed: self.settings.speed, keep_pitch: self.settings.keep_pitch });
				self.save_settings();
				json!(self.settings.speed)
			}
			"sleep" => {
				let minutes = arg.as_u64().unwrap_or(0) as u32;
				json!(if minutes == 0 { self.sleep.cancel() } else { self.sleep.set(minutes, Instant::now()) })
			}
			"record" => {
				self.record(&mut out);
				said(out)
			}
			"record_pause" => {
				if !self.tuner.is_recording() {
					say(&mut out, "Not recording".into());
				} else {
					let pause = !self.tuner.recording_paused();
					self.tuner.set_recording_paused(pause);
					say(&mut out, (if pause { "Recording paused" } else { "Recording resumed" }).into());
				}
				said(out)
			}
			"record_songs" => {
				self.settings.recording.split_songs = !self.settings.recording.split_songs;
				self.save_settings();
				json!(self.settings.recording.split_songs)
			}
			"save_buffer" => {
				match self.save_buffer() {
					Ok(p) => saved_event(&mut out, &format!("Buffer saved: {}", p.display())),
					Err(e) => say(&mut out, e),
				}
				said(out)
			}
			"write_segment" => {
				let which = match arg.as_str() {
					Some("previous") => Some(Which::Previous),
					Some("next") => Some(Which::Next),
					Some("all") => None,
					_ => Some(Which::Current),
				};
				self.write_segments(&mut out, which);
				said(out)
			}
			"details" => {
				let st = station(&arg)?;
				if let Some(guide) = st.id.strip_prefix("tunein:").map(String::from) {
					let (sources, mut full) = (self.sources.clone(), st.clone());
					self.spawn(async move {
						if let Ok(d) = sources.tunein_details(&guide).await {
							full.details = d;
						}
						Done::Out(json!({ "k": "details", "id": full.id, "station": full }))
					});
				}
				json!(self.details(&st))
			}
			"details_text" => json!(self.details(&station(&arg)?)),
			"history" => {
				let st = station(&arg)?;
				let sources = self.sources.clone();
				self.spawn(async move {
					let items = sources.history(&st).await.unwrap_or_default();
					let rows: Vec<String> = items
						.iter()
						.map(|i| match i.played_at.and_then(|t| SystemTime::now().duration_since(t).ok()) {
							Some(ago) => format!("{}, {} ago", i.title, fmt_dur(ago.as_secs_f32())),
							None => i.title.clone(),
						})
						.collect();
					Done::Out(json!({ "k": "history", "name": st.name, "items": rows }))
				});
				Value::Null
			}
			"search" => {
				let pick = |k: &str| arg[k].as_str().filter(|s| !s.is_empty()).map(String::from);
				let query = SearchQuery {
					name: arg["name"].as_str().unwrap_or_default().to_string(),
					genre: pick("genre"),
					country: pick("country"),
					language: pick("language"),
					sort: sort_of(&arg["sort"]),
				};
				if self.settings.remember_search(&query.name) {
					self.save_settings();
				}
				let (sources, seq, tx) = (self.sources.clone(), arg["seq"].clone(), self.done_tx.clone());
				if let Some(older) = self.search_task.take() {
					older.abort();
				}
				// One event for each directory with results, then one that says it is over.
				self.search_task = Some(self.engine.ctx.rt.spawn(async move {
					// `at`: the row each station goes in, one after the other.
					let event = |found: Vec<(usize, Station)>, done: bool| {
						let (at, stations): (Vec<usize>, Vec<Station>) = found.into_iter().unzip();
						Done::Out(json!({ "k": "search", "seq": seq, "at": at, "stations": stations, "done": done }))
					};
					sources.search_each(&query, |found| tx.send(event(found, false)).is_ok()).await;
					let _ = tx.send(event(Vec::new(), true));
				}));
				Value::Null
			}
			// Search is open: get the lists it looks through whole.
			"warm" => {
				let sources = self.sources.clone();
				self.engine.ctx.rt.spawn(async move { sources.warm().await });
				Value::Null
			}
			"detect" => {
				let original = arg.get("station").map(station).transpose()?;
				let page = arg["page"].as_str().or_else(|| arg.as_str()).unwrap_or_default().to_string();
				let seq = arg["seq"].as_u64().unwrap_or_default();
				let (client, sources, tx) = (self.engine.ctx.client.clone(), self.sources.clone(), self.done_tx.clone());
				self.cancel_scan();
				self.scan_task = Some(self.engine.ctx.rt.spawn(async move {
					let result = match original {
						Some(original) => Ok(blindradio_core::replacement::find(&sources, &original).await),
						None => blindradio_core::page::find(&sources, &client, &page).await.map_err(|e| e.to_string()),
					};
					let _ = tx.send(Done::Out(scan_event(seq, result)));
				}));
				Value::Null
			}
			"clear_searches" => {
				self.settings.recent_searches.clear();
				self.save_settings();
				Value::Null
			}
			// The place in the dial of any station but the one playing.
			"random" => json!(blindradio_core::station::random(&self.dial, self.tuner.playing().map(|p| p.id.as_str()))),
			"is_receiver" => json!(self.tuner.playing().is_some_and(|p| receiver::state(&p.url).is_some())),
			"receiver" => {
				let (_, r) = self.receiver()?;
				receiver_json(&r)
			}
			"receiver_tune" => json!(self.tune_receiver(&arg)?),
			"receiver_change" => {
				self.change_receiver(&arg)?;
				Value::Null
			}
			// `arg` is a private copy of the folder the favorites are shared through.
			"sync" => {
				let shared = Path::new(arg.as_str().ok_or("folder")?);
				let merged = sync::merge(&self.data, shared, &self.library.favorites, &self.library.fav_folders).map_err(|e| e.to_string())?;
				if merged.news() {
					merged.apply(&mut self.library);
					self.library.save(&self.data).map_err(|e| e.to_string())?;
				}
				merged.save(&self.data, shared).map_err(|e| e.to_string())?;
				json!({ "news": merged.news(), "file": merged.file_name() })
			}
			"receiver_favorite" => {
				let (st, r) = self.receiver()?;
				let tuned = r.saved(&st, r.link().ok_or("An FM-DX receiver has no saved frequencies")?);
				let added = !self.library.is_favorite_station(&tuned);
				if added {
					self.library.toggle_favorite(&tuned);
					self.save_library();
				}
				json!(added)
			}
			"cancel_detection" => {
				self.cancel_scan();
				Value::Null
			}
			"replace_stream" => {
				let original = station(&arg["original"])?;
				let url = arg["url"].as_str().filter(|url| !url.is_empty()).ok_or("No stream address")?;
				let mut library = self.library.clone();
				let changed = library.replace_station_url(&original.id, &original.url, url);
				if changed {
					library.save(&self.data).map_err(|e| e.to_string())?;
					self.library = library;
					let update = |st: &mut Station| {
						if st.id == original.id && st.url == original.url {
							st.url = url.to_string();
						}
					};
					if let Some(remembered) = self.remembered.as_mut() {
						update(remembered);
					}
					for station in &mut self.played {
						update(station);
					}
					if self.settings.replace_station_url(&original.id, &original.url, url) {
						self.save_settings();
					}
				}
				json!(changed)
			}
			"librefm_login" => {
				// Signs in with the user name and password; the password is not kept.
				let (user, password) = (arg["user"].as_str().unwrap_or_default().to_string(), arg["password"].as_str().unwrap_or_default().to_string());
				self.spawn(async move {
					Done::Out(match blindradio_core::scrobble::librefm_login(&user, &password).await {
						Ok((name, key)) => json!({ "k": "librefm", "name": name, "key": key }),
						Err(e) => json!({ "k": "say", "text": format!("Libre.fm: {e}") }),
					})
				});
				Value::Null
			}
			"listenbrainz_check" => {
				let server = arg["server"].as_str().map(str::to_string);
				let token = arg["token"].as_str().unwrap_or_default().to_string();
				self.spawn(async move {
					let text = match blindradio_core::scrobble::listenbrainz_user(server.as_deref(), &token).await {
						Ok(user) => format!("ListenBrainz token works, user {user}"),
						Err(e) => format!("ListenBrainz: {e}"),
					};
					Done::Out(json!({ "k": "say", "text": text }))
				});
				Value::Null
			}
			"eq_save" => {
				let name = arg.as_str().unwrap_or_default().trim().to_string();
				if name.is_empty() {
					return Err("no name".into());
				}
				let eq = &mut self.settings.eq;
				let saved = blindradio_core::settings::SavedEqPreset {
					name: name.clone(),
					bands: eq.bands,
					preamp_db: eq.preamp_db,
					preamp_enabled: eq.preamp_enabled,
					..serde_json::from_value(json!({ "name": name })).map_err(|e| e.to_string())?
				};
				eq.saved.retain(|p| p.name != name);
				eq.saved.push(saved);
				eq.saved_name = Some(name);
				self.save_settings();
				Value::Null
			}
			"eq_delete" => {
				let name = arg.as_str().unwrap_or_default();
				let eq = &mut self.settings.eq;
				eq.saved.retain(|p| p.name != name);
				if eq.saved_name.as_deref() == Some(name) {
					eq.saved_name = None;
				}
				self.save_settings();
				Value::Null
			}
			"eq_apply_saved" => {
				let name = arg.as_str().unwrap_or_default();
				let eq = &mut self.settings.eq;
				let p = eq.saved.iter().find(|p| p.name == name).cloned().ok_or("no such preset")?;
				eq.bands = p.bands;
				eq.preamp_db = p.preamp_db;
				eq.preamp_enabled = p.preamp_enabled;
				// Like the desktop: a saved preset becomes the Custom store too.
				eq.custom_bands = p.bands;
				eq.custom_preamp_db = p.preamp_db;
				eq.custom_preamp_enabled = p.preamp_enabled;
				eq.preset = EqPreset::Custom;
				eq.saved_name = Some(p.name);
				eq.enabled = true;
				self.save_settings();
				self.refresh_sound();
				Value::Null
			}
			"filters" => {
				let sources = self.sources.clone();
				self.spawn(async move {
					let f = sources.filters().await;
					Done::Out(json!({ "k": "filters", "genres": f.genres, "countries": f.countries, "languages": f.languages }))
				});
				Value::Null
			}
			"sorts" => Value::Array(SORTS.iter().enumerate().map(|(i, s)| json!({ "i": i, "name": s.label() })).collect()),
			"browse" => match arg["id"].as_str().or(arg.as_str()) {
				None => nodes_json(&Sources::directories()),
				Some(id) => {
					let (id, sort) = (id.to_string(), sort_of(&arg["sort"]));
					let sources = self.sources.clone();
					self.spawn(async move {
						Done::Out(match sources.children(&id, sort).await {
							Ok(nodes) => json!({ "k": "browse", "id": id, "nodes": nodes_json(&nodes) }),
							Err(e) => json!({ "k": "browse", "id": id, "error": e.to_string() }),
						})
					});
					Value::Null
				}
			},
			"directories" => Value::Array(
				Sources::directories()
					.iter()
					.filter_map(|n| match n {
						Node::Folder { id, name } => Some(json!({ "id": id, "name": name })),
						_ => None,
					})
					.collect(),
			),
			"starter" => {
				self.get_starter();
				Value::Null
			}
			"settings" => serde_json::to_value(&self.settings).map_err(|e| e.to_string())?,
			"set_settings" => {
				let mut s: Settings = serde_json::from_value(arg).map_err(|e| e.to_string())?;
				s.buffers = s.buffers.clamped();
				self.settings = s;
				self.save_settings();
				self.apply_settings();
				Value::Null
			}
			"android" => {
				// Recordings go where the phone's file apps look, unless Settings says otherwise.
				if self.settings.recording.dir.is_none()
					&& let Some(dir) = arg["record_dir"].as_str()
				{
					self.settings.recording.dir = Some(dir.into());
					self.save_settings();
				}
				json!({ "play_last": self.settings.play_last_at_startup, "first": self.played.is_empty() })
			}
			"presets" => Value::Array(
				PRESETS
					.iter()
					.map(|p| json!({ "id": serde_json::to_value(p).unwrap_or_default(), "name": p.label() }))
					.collect(),
			),
			"set_preset" => {
				let p: EqPreset = serde_json::from_value(arg).map_err(|e| e.to_string())?;
				apply_preset(&mut self.settings.eq, p);
				self.settings.eq.enabled = true;
				self.save_settings();
				self.refresh_sound();
				Value::Null
			}
			"eq" => {
				// Bands moved by hand: the Custom preset holds them.
				let mut eq: EqSettings = serde_json::from_value(arg).map_err(|e| e.to_string())?;
				if eq.preset == EqPreset::Custom {
					eq.custom_bands = eq.bands;
					eq.custom_preamp_db = eq.preamp_db;
					eq.custom_preamp_enabled = eq.preamp_enabled;
				}
				self.settings.eq = eq;
				self.save_settings();
				self.refresh_sound();
				Value::Null
			}
			"station_settings" => {
				let id = arg.as_str().unwrap_or_default();
				serde_json::to_value(self.settings.station_overrides.get(id).cloned().unwrap_or_default())
					.map_err(|e| e.to_string())?
			}
			"set_station_settings" => {
				let id = arg["id"].as_str().ok_or("id")?.to_string();
				let s = serde_json::from_value(arg["settings"].clone()).map_err(|e| e.to_string())?;
				self.settings.station_overrides.insert(id, s);
				self.save_settings();
				self.refresh_sound();
				Value::Null
			}
			"schedules" => serde_json::to_value(&self.settings.schedules).map_err(|e| e.to_string())?,
			"schedule_add" => {
				let mut e: ScheduledRecording = serde_json::from_value(arg).map_err(|e| e.to_string())?;
				e.id = uuid_like();
				e.enabled = true;
				self.settings.schedules.push(e);
				self.save_settings();
				Value::Null
			}
			"schedule_remove" => {
				let id = arg.as_str().unwrap_or_default();
				self.settings.schedules.retain(|e| e.id != id);
				self.save_settings();
				Value::Null
			}
			"schedule_toggle" => {
				let id = arg.as_str().unwrap_or_default();
				if let Some(e) = self.settings.schedules.iter_mut().find(|e| e.id == id) {
					e.enabled = !e.enabled;
				}
				self.save_settings();
				Value::Null
			}
			"next_schedule" => json!(self.next_schedule()),
			_ => return self.list_op(op, arg),
		})
	}
}

fn say(out: &mut Vec<Value>, text: String) {
	out.push(json!({ "k": "say", "text": text }));
}

/// A file was written: said, and Android's media index learns of it.
fn saved_event(out: &mut Vec<Value>, text: &str) {
	let path = text.split_once(": ").map(|(_, p)| p.to_string());
	out.push(json!({ "k": "saved", "text": text, "paths": path.into_iter().collect::<Vec<_>>() }));
}

fn sort_of(v: &Value) -> Sort {
	match v.as_u64().and_then(|i| SORTS.get(i as usize)) {
		Some(&field) => Sort { field, reverse: !matches!(field, SortField::Name | SortField::Country | SortField::Language) },
		None => Sort::default(),
	}
}

fn scan_event(seq: u64, result: Result<Vec<Station>, String>) -> Value {
	match result {
		Ok(stations) => json!({ "k": "detected", "seq": seq, "stations": stations }),
		Err(error) => json!({ "k": "detected", "seq": seq, "error": error }),
	}
}

fn uuid_like() -> String {
	format!("{:x}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()))
}

pub fn nodes_json(nodes: &[Node]) -> Value {
	Value::Array(
		nodes
			.iter()
			.map(|n| match n {
				Node::Folder { id, name } => json!({ "t": "folder", "id": id, "name": name }),
				Node::Station(s) => json!({ "t": "station", "s": s }),
				Node::LoadMore { id } => json!({ "t": "more", "id": id }),
			})
			.collect(),
	)
}

// ---- JNI ----
//
// By hand, by slot in the JNI function table: the table's layout is fixed by the
// JNI spec, and jni-sys changes shape between versions cargo picks.

type Env = *const *const *const c_void;
type Obj = *mut c_void;

/// The JNI function in table slot `index` (slots per jni.h, reserved slots counted).
unsafe fn jni<F: Copy>(env: Env, index: usize) -> F {
	unsafe { std::mem::transmute_copy(&*(*env).add(index)) }
}

const NEW_GLOBAL_REF: usize = 21;
const GET_ARRAY_LENGTH: usize = 171;
const NEW_BYTE_ARRAY: usize = 176;
const GET_BYTE_ARRAY_REGION: usize = 200;
const SET_BYTE_ARRAY_REGION: usize = 208;
const GET_JAVA_VM: usize = 219;

unsafe fn read_bytes(env: Env, arr: Obj) -> Vec<u8> {
	if arr.is_null() {
		return Vec::new();
	}
	unsafe {
		let len: extern "system" fn(Env, Obj) -> i32 = jni(env, GET_ARRAY_LENGTH);
		let get: extern "system" fn(Env, Obj, i32, i32, *mut u8) = jni(env, GET_BYTE_ARRAY_REGION);
		let n = len(env, arr).max(0);
		let mut buf = vec![0u8; n as usize];
		get(env, arr, 0, n, buf.as_mut_ptr());
		buf
	}
}

unsafe fn new_bytes(env: Env, data: &[u8]) -> Obj {
	unsafe {
		let new: extern "system" fn(Env, i32) -> Obj = jni(env, NEW_BYTE_ARRAY);
		let set: extern "system" fn(Env, Obj, i32, i32, *const u8) = jni(env, SET_BYTE_ARRAY_REGION);
		let arr = new(env, data.len() as i32);
		if !arr.is_null() {
			set(env, arr, 0, data.len() as i32, data.as_ptr());
		}
		arr
	}
}

fn panic_text(e: Box<dyn std::any::Any + Send>) -> String {
	e.downcast_ref::<&str>()
		.map(|s| s.to_string())
		.or_else(|| e.downcast_ref::<String>().cloned())
		.unwrap_or_else(|| "engine panic".into())
}

/// `Native.init(context, dataDir)`: the engine handle, or 0 with nothing started.
///
/// # Safety
/// Called by the JVM only, on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_serrebi_blindradio_Native_init(
	env: Env,
	_class: Obj,
	context: Obj,
	dir: Obj,
) -> i64 {
	unsafe {
		// cpal asks Android's AudioManager for devices through this context.
		static CONTEXT: std::sync::Once = std::sync::Once::new();
		CONTEXT.call_once(|| {
			let get_vm: extern "system" fn(Env, *mut Obj) -> i32 = jni(env, GET_JAVA_VM);
			let global_ref: extern "system" fn(Env, Obj) -> Obj = jni(env, NEW_GLOBAL_REF);
			let mut vm: Obj = std::ptr::null_mut();
			get_vm(env, &mut vm);
			ndk_context::initialize_android_context(vm, global_ref(env, context));
		});
		let dir = PathBuf::from(String::from_utf8_lossy(&read_bytes(env, dir)).into_owned());
		match catch_unwind(|| Core::new(&dir)) {
			Ok(Ok(core)) => Box::into_raw(Box::new(core)) as i64,
			_ => 0,
		}
	}
}

/// `Native.call(handle, op, json)`: `{"ok": value}` or `{"err": text}`, as UTF-8 JSON.
///
/// # Safety
/// Called by the JVM only, on the main thread, with a handle from `init`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_serrebi_blindradio_Native_call(
	env: Env,
	_class: Obj,
	handle: i64,
	op: Obj,
	arg: Obj,
) -> Obj {
	unsafe {
		let op = String::from_utf8_lossy(&read_bytes(env, op)).into_owned();
		let arg = read_bytes(env, arg);
		let arg: Value = serde_json::from_slice(&arg).unwrap_or(Value::Null);
		let reply = if handle == 0 {
			json!({ "err": "engine not started" })
		} else {
			let core = &mut *(handle as *mut Core);
			match catch_unwind(AssertUnwindSafe(|| core.call(&op, arg))) {
				Ok(Ok(v)) => json!({ "ok": v }),
				Ok(Err(e)) => json!({ "err": e }),
				Err(p) => json!({ "err": panic_text(p) }),
			}
		};
		new_bytes(env, reply.to_string().as_bytes())
	}
}

/// In kHz, as it is typed.
fn width_text(hz: u32) -> String {
	(f64::from(hz) / 1000.0).to_string()
}

/// A web receiver for the Tune receiver screen.
fn receiver_json(r: &State) -> Value {
	json!({
		"text": r.describe(),
		"number": r.number(r.hz),
		"unit": r.unit(),
		"range": r.range(),
		"summary": r.summary(),
		"others": r.others,
		"waiting": r.waiting,
		"station": r.station,
		"signal": r.signal_label(),
		"tunable": r.tunable,
		"refused": r.refused,
		"shared": r.kind == Kind::FmDx,
		"savable": r.link().is_some(),
		"mode": r.mode.map(|m| m.id),
		"modes": r.kind.modes().iter().map(|m| json!({ "id": m.id, "name": m.label })).collect::<Vec<_>>(),
		"steps": r.steps(),
		"widths": r.widths().into_iter().map(width_text).collect::<Vec<_>>(),
		"width": r.width.map(width_text),
		"squelches": if r.kind == Kind::OpenWebRx { SQUELCH.step_by(5).collect() } else { Vec::new() },
		"squelch": r.squelch,
		"decoders": r.decoders.iter().map(|d| json!({ "id": d.id, "name": d.label })).collect::<Vec<_>>(),
		"decoder": r.decoder.map(|d| d.id),
		"tone": r.tone,
		"decoded": r.text,
		"mono": r.mono,
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn nodes_carry_kind_and_station() {
		let st = Station {
			id: "custom:1".into(),
			name: "A".into(),
			url: "http://a".into(),
			source: Default::default(),
			info: None,
			details: Default::default(),
		};
		let v = nodes_json(&[
			Node::Folder { id: "f".into(), name: "F".into() },
			Node::Station(st.clone()),
			Node::LoadMore { id: "m".into() },
		]);
		assert_eq!(v[0]["t"], "folder");
		assert_eq!(v[1]["s"]["name"], "A");
		assert_eq!(serde_json::from_value::<Station>(v[1]["s"].clone()).unwrap(), st);
		assert_eq!(v[2]["t"], "more");
	}

	#[test]
	fn durations_and_sorts() {
		assert_eq!(fmt_dur(200.0), "3:20");
		assert_eq!(fmt_dur(3753.0), "1:02:33");
		assert_eq!(sort_of(&json!(1)).field, SortField::Name);
		assert!(!sort_of(&json!(1)).reverse);
		assert_eq!(sort_of(&Value::Null), Sort::default());
	}

	#[test]
	fn saved_event_carries_path() {
		let mut out = Vec::new();
		saved_event(&mut out, "Recording saved: /x/y.mp3");
		assert_eq!(out[0]["paths"][0], "/x/y.mp3");
	}

	#[test]
	fn scan_failure_carries_the_request_id() {
		let event = scan_event(7, Err("Timed out".into()));
		assert_eq!(event["k"], "detected");
		assert_eq!(event["seq"], 7);
		assert_eq!(event["error"], "Timed out");
		assert!(event.get("stations").is_none());
	}
}
