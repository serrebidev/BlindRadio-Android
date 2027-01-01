//! BlindRadio's engine for Android: `blindradio-core` behind two JNI calls.
//!
//! Kotlin owns the screen; Rust owns playback, the library and the directories.
//! Every call is `call(op, json) -> json`, with UTF-8 byte arrays both ways so
//! station names never pass through JNI's modified UTF-8. All calls come from
//! the Android main thread: the core's audio output may not change threads.
//!
//! `lists.rs` holds the library operations (lists, folders, moves, import, export).

mod lists;

patois::embed_domain!();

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
use blindradio_core::history::{self, SessionHistory};
use blindradio_core::import;
use blindradio_core::library::{Folder, Library, StationDest};
use blindradio_core::output::{DeviceEvent, MixerCmd, Output, output_devices};
use blindradio_core::receiver::{self, chat, Change, Fine, Kind, Narrowed, SQUELCH, Seek, Sought, State, TONES};
use blindradio_core::record::WavSave;
use blindradio_core::schedule::{Repeat, ScheduledRecording};
use blindradio_core::segments::{Jump, Which};
use blindradio_core::settings::{ChannelMode, EqPreset, EqSettings, MAX_SPEED, MIN_SPEED, Settings, SleepAction, StationEq, StationSettings};
use blindradio_core::sleep::SleepTimer;
use blindradio_core::sources::{ADD_CAP, Endpoints, Node, SearchQuery, Sort, SortField, Sources, frequencies, networks};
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
/// A seek that gets no answer from the receiver this long is over.
const SEEK_GIVES_UP: Duration = Duration::from_secs(5);
/// Schedules are of shortwave and below.
const SHORTWAVE_END: u64 = 30_000_000;
/// Frequency directory rows shown at most.
const FREQUENCY_ROWS: usize = 500;
/// Time to cancel the sleep timer before it closes the app.
const SLEEP_WARNING: Duration = Duration::from_secs(15);

enum Search {
	/// The next station, up (true) or down.
	Station(Seek, bool),
	/// The best spot of this one, with the filter as it has to be for that.
	Spot { fine: Fine, filter: Option<Narrowed> },
}

/// A search of the band, one step at a time.
struct Seeking {
	url: String,
	search: Search,
	asked: u64,
	since: Instant,
	/// How long it listens to this frequency.
	listens: Duration,
	/// The strongest heard here so far.
	loudest: i32,
	/// The receiver was there the last time it was looked at, and when that began.
	there: Option<Instant>,
}

impl Seeking {
	fn new(url: String, search: Search, asked: u64) -> Seeking {
		let mut new = Seeking { url, search, asked, since: Instant::now(), listens: Duration::ZERO, loudest: i32::MIN, there: None };
		new.measure(asked);
		new
	}

	/// On to the next frequency.
	fn measure(&mut self, hz: u64) {
		let speech = matches!(&self.search, Search::Spot { fine, .. } if fine.speech);
		(self.asked, self.since, self.loudest, self.there) = (hz, Instant::now(), i32::MIN, None);
		self.listens = if speech { SPEECH_LISTENS } else { seek_listens() };
	}
}

/// Where speech has to be caught between its pauses.
const SPEECH_LISTENS: Duration = Duration::from_millis(1800);
/// A receiver's first answer from a new frequency still has the signal of the one before.
const SIGNAL_SETTLES: Duration = Duration::from_millis(400);

/// The signal must be from the new frequency, and servers take listeners that hurry, or that keep
/// a steady beat, for robots.
fn seek_listens() -> Duration {
	let odd = SystemTime::now().duration_since(UNIX_EPOCH).is_ok_and(|t| t.subsec_micros() % 2 == 1);
	Duration::from_millis(if odd { 1500 } else { 1000 })
}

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
	/// Songs heard since the station was tuned in, for stations that publish none.
	history: SessionHistory,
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
	/// The sleep timer has ended: when it closes the app.
	sleep_acts: Option<Instant>,
	/// Scheduled entries already started: (entry id, occurrence).
	sched_fired: HashSet<(String, u64)>,
	sched_active: Option<(String, u64)>,
	last_sched_poll: Instant,
	/// When to ask whether the SerrebiRadio list changed.
	starter_due: Instant,
	/// The web receiver last tuned from here: station address, Hz, when.
	tuned: Option<(String, u64, Instant)>,
	seeking: Option<Seeking>,
	/// The last message of a receiver's chat that was said.
	chat_seen: u64,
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
		chat::set_name(&settings.receiver_name);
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
			history: SessionHistory::default(),
			heard: None,
			played: Vec::new(),
			played_at: None,
			stepping: false,
			playing_since: None,
			reported: false,
			sleep: SleepTimer::default(),
			sleep_acts: None,
			sched_fired: HashSet::new(),
			sched_active: None,
			last_sched_poll: Instant::now(),
			starter_due: Instant::now() + STARTER_FIRST,
			tuned: None,
			seeking: None,
			chat_seen: 0,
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
		chat::set_name(&self.settings.receiver_name);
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
		let st = self.tuner.playing().ok_or_else(|| patois::t("No radio receiver is playing"))?;
		let state = receiver::state(&st.url)
			.ok_or_else(|| if receiver::is_known(&st.url) { patois::t("Receiver not connected") } else { patois::t("No radio receiver is playing") })?;
		if state.hz == 0 {
			return Err(patois::t("Receiver still connecting"));
		}
		Ok((st.clone(), state))
	}

	/// `{"text": "98.5"}`, `{"up": true, "by": 5000}` (no `by`: the usual step), `{"hz": 9410000}`
	/// or `{"mode": "usb"}`, which goes with any of them.
	fn tune_receiver(&mut self, arg: &Value) -> Result<String, String> {
		self.halt();
		let (st, mut state) = self.receiver()?;
		if !state.tunable {
			return Err(format!("{}. {}", patois::t("This receiver does not let listeners tune"), state.summary()));
		}
		let from = self.tuned_hz(&st, &state);
		let hz = if let Some(text) = arg["text"].as_str() {
			state.parse(text).ok_or_else(|| match state.other_band(text) {
				Some(band) => fill(patois::t("That frequency is in the band {band}. Choose it with the Band button."), "band", &band.name),
				None => fill(patois::t("Enter a frequency within {range}"), "range", state.range()),
			})?
		} else if let Some(hz) = arg["hz"].as_u64() {
			hz
		} else if let Some(up) = arg["up"].as_bool() {
			state.step(from, arg["by"].as_u64(), up)
		} else {
			from
		};
		let mode = arg["mode"].as_str();
		if !receiver::tune(&st.url, hz, mode) {
			return Err(patois::t("Receiver not connected"));
		}
		self.tuned = Some((st.url, hz, Instant::now()));
		state.hz = hz;
		state.mode = state.modes.iter().copied().find(|m| Some(m.id) == mode).or(state.mode);
		Ok(state.describe())
	}

	/// `{"width": "2.4"}` in kHz (blank: automatic), `{"squelch": -80}` or null, `{"decoder": "rtty170"}`
	/// or null, `{"tone": "1000"}`, `{"mono": true}`, `{"edges": ["-4900", "4900"]}` in Hz,
	/// `{"antenna": 1}`, `{"filter": [0, true]}`, `{"band": 2}` or `{"programme": 3}`.
	fn change_receiver(&mut self, arg: &Value) -> Result<(), String> {
		let (st, state) = self.receiver()?;
		let (name, value) = arg.as_object().and_then(|o| o.iter().next()).ok_or("change")?;
		let text = value.as_str().map(str::trim).filter(|t| !t.is_empty());
		let at = |v: &Value| v.as_u64().map(|i| i as usize).ok_or_else(|| name.clone());
		let change = match name.as_str() {
			"edges" => {
				let end = |i: usize| value[i].as_str().unwrap_or_default();
				let (low, high) = state.parse_edges(end(0), end(1)).ok_or_else(|| patois::t("Enter a low cut and a higher high cut, in Hz"))?;
				Change::Edges(low, high)
			}
			"antenna" => Change::Antenna(at(value)?),
			"filter" => Change::Filter(at(&value[0])?, value[1].as_bool().unwrap_or_default()),
			"band" => {
				// Another band is another frequency.
				self.halt();
				self.tuned = None;
				Change::Band(at(value)?)
			}
			"programme" => Change::Programme(at(value)?),
			"width" => Change::Width(match text {
				Some(text) => Some(state.parse_width(text).ok_or_else(|| patois::t("Enter a filter width from 0.05 kHz, or leave it blank for automatic"))?),
				None => None,
			}),
			"squelch" => Change::Squelch(value.as_i64().and_then(|v| i32::try_from(v).ok()).filter(|v| SQUELCH.contains(v))),
			"decoder" => Change::Decoder(state.decoders.iter().find(|d| Some(d.id) == text).copied()),
			"tone" => Change::Tone(
				text.and_then(|t| t.parse().ok())
					.filter(|t| TONES.contains(t))
					.ok_or_else(|| fill(patois::t("Enter a tone from {range} Hz"), "range", format!("{} - {}", TONES.start(), TONES.end())))?,
			),
			"mono" => Change::Mono(value.as_bool().unwrap_or_default()),
			_ => return Err("change".into()),
		};
		receiver::change(&st.url, change).then_some(()).ok_or_else(|| patois::t("Receiver not connected"))
	}

	/// Stops a search. One for the best spot goes back to where it began. What to say.
	fn halt(&mut self) -> Option<String> {
		let Seeking { url, search, .. } = self.seeking.take()?;
		Some(match search {
			Search::Station(..) => patois::t("Seek stopped"),
			Search::Spot { fine, filter } => {
				drop(filter);
				receiver::tune(&url, fine.from(), None);
				self.tuned = Some((url, fine.from(), Instant::now()));
				patois::t("Tuning stopped")
			}
		})
	}

	/// The frequency the receiver is on, or was just sent to.
	fn tuned_hz(&self, st: &Station, state: &State) -> u64 {
		match &self.tuned {
			Some((url, hz, at)) if *url == st.url && (state.waiting || at.elapsed() < TUNE_SETTLES) => *hz,
			_ => state.hz,
		}
	}

	/// Seek up (true) or down (false), or look for the best spot of this station ("spot"). A second
	/// press, or null, stops it. What to say, and where a stopped search went back to.
	fn seek_receiver(&mut self, what: &Value) -> Result<Value, String> {
		let stopped = self.halt();
		if stopped.is_some() || what.is_null() {
			let number = self.receiver().ok().map(|(st, r)| r.number(self.tuned_hz(&st, &r)));
			return Ok(json!({ "text": stopped.unwrap_or_else(|| patois::t("Seek stopped")), "number": number }));
		}
		let (st, mut state) = self.receiver()?;
		state.hz = self.tuned_hz(&st, &state);
		let (search, text) = match what.as_bool() {
			Some(up) => (Search::Station(Seek::new(up), up), patois::t("Seeking")),
			None => match Fine::new(&state) {
				Some(fine) => (Search::Spot { fine, filter: Narrowed::new(&st.url) }, patois::t("Looking for the best spot")),
				None => return Ok(json!({ "text": state.describe() })),
			},
		};
		self.seeking = Some(Seeking::new(st.url, search, state.hz));
		Ok(json!({ "text": text }))
	}

	/// The playing receiver on the frequency it is on now, as a station of its own.
	fn tuned_station(&mut self) -> Result<Station, String> {
		self.halt();
		let (st, mut r) = self.receiver()?;
		r.hz = self.tuned_hz(&st, &r);
		Ok(r.saved(&st, r.link().ok_or_else(|| patois::t("This receiver has no saved frequencies"))?))
	}

	/// From poll(): the next step of a search, once the receiver has been heard where it is.
	fn seek_tick(&mut self, out: &mut Vec<Value>) {
		let Some(seeking) = &mut self.seeking else { return };
		let playing = self.tuner.playing().is_some_and(|p| p.url == seeking.url);
		let state = receiver::state(&seeking.url)
			.filter(|r| playing && !r.refused && r.can_seek() && seeking.since.elapsed() <= SEEK_GIVES_UP);
		let Some(mut now) = state else {
			let (url, text) = (seeking.url.clone(), self.halt());
			let number = receiver::state(&url).map(|r| r.number(self.tuned.as_ref().filter(|t| t.0 == url).map_or(r.hz, |t| t.1)));
			let mut event = json!({ "k": "seek", "text": text });
			if let Some(number) = number {
				event["number"] = json!(number);
			}
			return out.push(event);
		};
		if now.waiting || now.hz != seeking.asked {
			return;
		}
		if seeking.there.get_or_insert_with(Instant::now).elapsed() < SIGNAL_SETTLES {
			return;
		}
		let signal = now.signal.unwrap_or(i32::MIN / 2);
		seeking.loudest = seeking.loudest.max(signal);
		if seeking.since.elapsed() < seeking.listens {
			return;
		}
		let (next, up) = match &mut seeking.search {
			Search::Station(seek, up) => (seek.next(&now), Some(*up)),
			Search::Spot { fine, .. } => {
				let signal = if fine.speech { seeking.loudest } else { signal };
				(fine.next(signal, now.is_fm() && (now.stereo == Some(true) || now.pi.is_some())), None)
			}
		};
		let (hz, found) = match next {
			Sought::Try(hz) => (hz, None),
			Sought::Found(hz) => (hz, Some(true)),
			Sought::Nothing(hz) => (hz, Some(false)),
		};
		if hz != now.hz && !receiver::tune(&seeking.url, hz, None) {
			return out.push(json!({ "k": "seek", "text": self.halt() }));
		}
		self.tuned = Some((seeking.url.clone(), hz, Instant::now()));
		let ended = up.is_some_and(|up| now.step(now.hz, None, up) == now.hz);
		now.hz = hz;
		let text = found.map(|found| match (up, found) {
			(Some(_), true) => now.describe(),
			(Some(_), false) if ended => patois::t("No station found up to the end of the band"),
			(Some(_), false) => patois::t("No station found, seek again to go on"),
			(None, true) => fill(patois::t("Best spot: {frequency}"), "frequency", now.describe()),
			(None, false) => fill(patois::t("Already on the best spot: {frequency}"), "frequency", now.describe()),
		});
		out.push(json!({ "k": "seek", "number": now.number(hz), "text": text }));
		match found {
			None => seeking.measure(hz),
			Some(_) => self.seeking = None,
		}
	}

	/// A title that only repeats what Tune receiver just said.
	fn said_by_tuning(&self, title: &str) -> bool {
		self.tuned.as_ref().is_some_and(|(url, _, at)| {
			at.elapsed() < TUNE_QUIET && receiver::state(url).is_some_and(|r| r.is_frequency(title))
		})
	}

	fn status_line(&self) -> String {
		let Some(st) = self.tuner.playing() else {
			return match self.tuner.recording_station() {
				Some(recorded) => fill(patois::t("Stopped, recording {station}"), "station", &recorded.name),
				None => patois::t("Stopped"),
			};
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
				tail.push(patois::t("paused"));
			}
			let behind = status.behind_seconds(&buffer);
			if behind >= 1.0 {
				tail.push(fill(patois::t("{time} behind live"), "time", fmt_dur(behind)));
			}
		}
		if self.tuner.is_recording() {
			let what = if self.tuner.recording_paused() { patois::t("recording paused") } else { patois::t("recording") };
			tail.push(match self.tuner.recording_station().filter(|_| self.tuner.recording_is_background()) {
				Some(recorded) => format!("{what} {}", recorded.name),
				None => what,
			});
		}
		if let Some(f) = self.tuner.format() {
			let ch = match f.channels {
				1 => patois::t("mono"),
				2 => patois::t("stereo"),
				n => fill(patois::t("{n} channels"), "n", n),
			};
			let khz = f.sample_rate as f32 / 1000.0;
			tail.push(match f.bitrate_kbps {
				Some(k) => format!("{}, {k} kbps, {khz} kHz, {ch}", f.codec),
				None => format!("{}, {khz} kHz, {ch}", f.codec),
			});
		}
		if let Some(left) = self.sleep.remaining(Instant::now()) {
			tail.push(fill(patois::t("sleep in {time}"), "time", fmt_dur(left.as_secs_f32())));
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
		add(&patois::t("Info"), s.info.clone());
		add(&patois::t("Slogan"), d.slogan.clone());
		add(&patois::t("Genre"), d.genre.clone());
		add(&patois::t("Country"), d.country.clone());
		add(&patois::t("Location"), d.location.clone());
		add(&patois::t("Language"), d.language.clone());
		add(&patois::t("Call sign"), d.call_sign.clone());
		add(&patois::t("Antenna"), d.antenna.clone());
		add(&patois::t("Equipment"), d.equipment.clone());
		add(&patois::t("About"), d.about.clone());
		let playing_here = self.tuner.playing().is_some_and(|p| p.id == s.id);
		match self.tuner.format().filter(|_| playing_here) {
			Some(f) => add(
				&patois::t("Format"),
				Some(match f.bitrate_kbps {
					Some(k) => format!("{} {k}k, {} Hz, {}", f.codec, f.sample_rate, fill(patois::t("{n} channels"), "n", f.channels)),
					None => format!("{}, {} Hz, {}", f.codec, f.sample_rate, fill(patois::t("{n} channels"), "n", f.channels)),
				}),
			),
			None => add(
				&patois::t("Format"),
				d.codec.clone().map(|c| match d.bitrate_kbps {
					Some(k) => format!("{c} {k}k"),
					None => c,
				}),
			),
		}
		if playing_here {
			add(&patois::t("Now playing"), self.tuner.heard_title().or_else(|| self.song.clone()));
		}
		add(&patois::t("Unavailable"), d.unavailable.clone());
		add(&patois::t("Homepage"), d.homepage.clone());
		add(&patois::t("Source"), Some(s.source.label().to_string()));
		add(&patois::t("Address"), Some(s.url.clone()));
		lines.join("\n")
	}

	/// A recording of another station goes on in the background. One of this station ends, unless
	/// it has a stream of its own already: this start cuts the stream it takes its sound from.
	fn play(&mut self, st: &Station, out: &mut Vec<Value>) {
		if !self.tuner.recording_is_background()
			&& self.tuner.recording_station_id().as_deref() == Some(st.id.as_str())
			&& let Some(t) = self.finish_recording()
		{
			saved_event(out, &t);
		}
		self.song = None;
		self.stepping = false;
		self.history.station_changed(&st.id);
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
		// A recording in the background is not playback's to end.
		let saved = if self.tuner.recording_is_background() { None } else { self.finish_recording() };
		self.song = None;
		self.playing_since = None;
		self.tuner.stop();
		saved
	}

	/// Ends the recording, if any: what to say about it.
	fn finish_recording(&mut self) -> Option<String> {
		match self.tuner.stop_recording()? {
			Ok(path) => Some(fill(patois::t("Recording saved: {path}"), "path", path.display())),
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
			self.say_status(out, &if paused { patois::t("Resumed") } else { patois::t("Paused") });
			return;
		}
		if self.tuner.playing().is_some() {
			if let Some(t) = self.stop() {
				saved_event(out, &t);
			}
		} else if let Some(st) = self.remembered.clone() {
			self.play(&st, out);
		} else {
			say(out, patois::t("Nothing to play"));
		}
	}

	/// Held in the time-shift buffer.
	fn paused(&self) -> bool {
		self.tuner.playing().is_some() && self.tuner.shift().is_some_and(|(_, status)| status.paused.load(Ordering::Relaxed))
	}

	/// What is new in the chat of the receiver playing. The listener's own message coming back
	/// means everybody has it.
	fn chat_tick(&mut self, out: &mut Vec<Value>) {
		let new = self.tuner.playing().map(|p| chat::news(&p.url, &mut self.chat_seen)).unwrap_or_default();
		for line in new {
			let refused = line.name.is_empty();
			let (text, wanted) = if line.own {
				(patois::t("Message sent"), self.settings.announce_actions)
			} else {
				(line.label(), refused || self.settings.announce_chat)
			};
			if wanted {
				out.push(json!({ "k": "chat", "text": text, "refused": refused }));
			}
		}
	}

	fn say_status(&self, out: &mut Vec<Value>, text: &str) {
		if self.settings.announce_status {
			say(out, text.into());
		}
	}

	fn behind_text(behind: f32) -> String {
		if behind >= 1.0 { fill(patois::t("{time} behind live"), "time", fmt_dur(behind)) } else { patois::t("Live") }
	}

	fn seek(&mut self, out: &mut Vec<Value>, direction: i32) {
		let Some((buffer, status)) = self.tuner.shift() else {
			return say(out, patois::t("No time-shift buffer"));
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
				say(out, patois::t("Live"));
			}
			Jump::Nowhere if self.tuner.segments().is_empty() => say(out, patois::t("No songs in the buffer")),
			Jump::Nowhere if forward => say(out, patois::t("No next song")),
			Jump::Nowhere => say(out, patois::t("No previous song")),
		}
	}

	fn played_step(&mut self, out: &mut Vec<Value>, delta: i32) {
		let next = self.played_at.map_or(-1, |at| at as i32 + delta);
		if next < 0 || next as usize >= self.played.len() {
			return say(out, if delta < 0 { patois::t("No earlier station") } else { patois::t("No later station") });
		}
		self.played_at = Some(next as usize);
		let st = self.played[next as usize].clone();
		self.play(&st, out);
		self.stepping = true;
	}

	fn record(&mut self, out: &mut Vec<Value>) {
		if self.tuner.is_recording() {
			if let Some(t) = self.finish_recording() {
				saved_event(out, &t);
			}
			return;
		}
		if self.tuner.playing().is_none() {
			return say(out, patois::t("Nothing to record"));
		}
		let song = self.tuner.heard_title().or_else(|| self.song.clone());
		match self.tuner.start_recording(song.as_deref()) {
			Ok(_) => say(out, patois::t("Recording")),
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
		let station = self.tuner.playing().ok_or_else(|| patois::t("No buffer"))?;
		let (buffer, _) = self.tuner.shift().ok_or_else(|| patois::t("No buffer"))?;
		if buffer.buffered_seconds() < 1.0 {
			return Err(patois::t("No buffer"));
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
				None => return say(out, patois::t("No such song in the buffer")),
			},
			None => self.tuner.segments(),
		};
		if segments.is_empty() {
			return say(out, patois::t("No songs in the buffer"));
		}
		let Some(writer) = self.tuner.segment_writer() else {
			return say(out, patois::t("No songs in the buffer"));
		};
		say(out, fill(patois::nt("Saving {n} song", "Saving {n} songs", segments.len() as u64), "n", segments.len()));
		self.spawn(async move {
			let done = tokio::task::spawn_blocking(move || writer.write(&segments).map_err(|e| e.to_string()))
				.await
				.map_err(|e| e.to_string())
				.and_then(|w| w);
			Done::Out(match done {
				Ok(paths) => json!({
					"k": "saved",
					"paths": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
					"text": fill(patois::nt("Saved {n} song", "Saved {n} songs", paths.len() as u64), "n", paths.len()),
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
			// A deleted entry has no end: it stops now.
			if end.is_none_or(|e| now >= e) || !self.tuner.is_recording() {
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
				say(out, fill(patois::t("Alarm: {station}"), "station", &entry.station.name));
				self.play(&entry.station, out);
				self.once_done(&entry.id);
				continue;
			}
			let Some(occ) = entry.occurrence_at(now) else { continue };
			if now >= entry.end_of(occ) || !self.sched_fired.insert((entry.id.clone(), occ)) {
				continue;
			}
			if self.tuner.is_recording() {
				warn(out, &patois::t("Scheduled recording skipped: already recording"));
				continue;
			}
			match self.tuner.start_background_recording(&entry.station) {
				Ok(_) => {
					say(out, fill(patois::t("Scheduled recording started: {station}"), "station", &entry.station.name));
					self.sched_active = Some((entry.id.clone(), occ));
				}
				Err(e) => warn(out, &fill(patois::t("Scheduled recording failed: {error}"), "error", e)),
			}
			break;
		}
	}

	/// Playback stops. Closing the app comes after a warning, and never while something records.
	fn sleep_ended(&mut self, now: Instant, out: &mut Vec<Value>) {
		let playing = self.tuner.playing().is_some();
		if let Some(t) = self.stop() {
			saved_event(out, &t);
		}
		if self.settings.sleep_action != SleepAction::Close {
			if playing {
				say(out, patois::t("Sleep timer: stopped"));
			}
		} else if self.tuner.is_recording() {
			warn(out, &patois::t("Sleep timer: still recording, BlindRadio stays open"));
		} else if playing {
			self.sleep_acts = Some(now + SLEEP_WARNING);
			warn(out, &patois::t("Sleep timer: BlindRadio closes in 15 seconds. To cancel, open Menu, Sound, Sleep timer, Off."));
		}
	}

	/// The browse folders with nothing above them: Networks, then the directories.
	fn browse_roots(&self) -> Vec<Node> {
		let mut roots: Vec<Node> = Sources::roots().into_iter().filter(|n| matches!(n, Node::Folder { id, .. } if id == "net")).collect();
		roots.extend(Sources::directories());
		roots.retain(|n| !matches!(n, Node::Folder { id, .. } if self.settings.disabled_sources.contains(id)));
		order_folders(&mut roots, self.settings.browse_order.get(""));
		roots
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
			.filter_map(|e| {
				let due = if e.alarm { e.alarm_due(now) } else { e.occurrence_at(now).filter(|_| e.is_due(now)) };
				// One that has started already must not wake the phone again.
				match due {
					Some(occ) if !self.sched_fired.contains(&(e.id.clone(), occ)) => Some(now),
					_ => e.next_after(now),
				}
			})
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
						self.say_status(&mut out, &patois::t("Playing"));
					}
					self.refresh_sound();
				}
				TunerEvent::Title { station_id, title, at } if here(&station_id) => {
					self.history.station_changed(&station_id);
					self.history.title(title.as_deref(), at);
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
					let unavailable = self.tuner.playing().filter(|p| p.id == station_id).and_then(|p| p.details.unavailable.clone());
					say(&mut out, fill(fill(patois::t("Failed: {name}: {reason}"), "reason", unavailable.unwrap_or(reason)), "name", name))
				}
				TunerEvent::Reconnecting { station_id } if here(&station_id) => {
					say(&mut out, patois::t("Connection lost. Reconnecting."))
				}
				TunerEvent::Reconnected { station_id } if here(&station_id) => say(&mut out, patois::t("Reconnected")),
				TunerEvent::RecordingFailed { .. } => warn(&mut out, &patois::t("The recorded station's stream was lost. The recording ended and was saved.")),
				TunerEvent::RecordingError(error) => warn(&mut out, &fill(patois::t("Recording problem: {error}"), "error", error)),
				TunerEvent::RecognitionError(error) => say(&mut out, fill(patois::t("Song recognition failed: {error}"), "error", error)),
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
					Ok(path) => saved_event(&mut out, &fill(patois::t("Recording saved: {path}"), "path", path.display())),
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
						say(&mut out, fill(patois::t("SerrebiRadio: {n} new stations"), "n", report.added));
					}
				}
				Done::Starter(Ok(None), _) => {}
				Done::Starter(Err(e), false) => say(&mut out, fill(patois::t("Starter list not loaded: {error}"), "error", e)),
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
			self.sleep_ended(now, &mut out);
		}
		if self.sleep_acts.take_if(|at| now >= *at).is_some() {
			// A recording that began since the warning is kept.
			if self.tuner.is_recording() {
				warn(&mut out, &patois::t("Sleep timer: still recording, BlindRadio stays open"));
			} else {
				self.stop();
				out.push(json!({ "k": "close" }));
			}
		}
		self.seek_tick(&mut out);
		self.chat_tick(&mut out);
		if now.duration_since(self.last_sched_poll) >= Duration::from_secs(1) {
			self.last_sched_poll = now;
			self.check_schedules(&mut out);
		}
		if now.duration_since(self.last_device_poll) >= DEVICE_POLL {
			self.last_device_poll = now;
			match self.output.borrow_mut().poll_devices(&output_devices) {
				Some(DeviceEvent::Lost) => say(&mut out, patois::t("Audio device lost")),
				Some(DeviceEvent::Back(name)) => say(&mut out, fill(patois::t("Using {device}"), "device", name)),
				None => {}
			}
		}
		let rate = self.output.borrow_mut().rate_changed();
		if let Some(rate) = rate {
			let (playing, paused) = (self.remembered_playing(), self.paused());
			// The restart would end it without a word.
			if !self.tuner.recording_is_background()
				&& let Some(t) = self.finish_recording()
			{
				saved_event(&mut out, &t);
			}
			self.tuner.set_rate(rate);
			if let Some(st) = playing {
				// Paused stays silent on the new output: Play starts it.
				if paused {
					self.remembered = Some(st);
					self.playing_since = None;
				} else {
					self.tuner.play(&st, Instant::now());
				}
			}
		}
		json!({
			"events": out,
			"playing": self.tuner.playing(),
			"line": self.status_line(),
			// Keeps the playback service (and its wake lock) up for a recording with nothing playing.
			"busy": self.tuner.is_recording() || self.sched_active.is_some() || self.sleep_acts.is_some(),
			"recording": self.tuner.is_recording(),
			"paused": self.paused(),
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
					}
					self.stepping = false;
					self.history.station_changed(&st.id);
					self.remembered = Some(st.clone());
					self.apply_station_volume(&st);
					self.tuner.focus(&self.dial, i, Instant::now());
					self.refresh_sound();
				}
				said(out)
			}
			"play" => {
				let st = station(&arg)?;
				self.play(&st, &mut out);
				said(out)
			}
			// Plays an address without filing it anywhere.
			"open_url" => {
				let url = lists::stream_url(arg.as_str().unwrap_or_default())?;
				let st = Station {
					id: format!("url:{url}"),
					name: url.clone(),
					url,
					source: Source::Custom,
					info: None,
					details: Default::default(),
				};
				self.play(&st, &mut out);
				said(out)
			}
			// What the station at an address calls itself, for the name field of a form.
			"station_name" => {
				let url = lists::stream_url(arg["url"].as_str().unwrap_or_default())?;
				let (client, seq) = (self.engine.ctx.client.clone(), arg["seq"].clone());
				self.spawn(async move {
					let name = blindradio_core::net::station_name(&client, &url).await.ok();
					Done::Out(json!({ "k": "name", "seq": seq, "name": name }))
				});
				Value::Null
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
					self.say_status(&mut out, &patois::t("Live"));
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
				self.sleep_acts = None;
				let text = if minutes == 0 { self.sleep.cancel() } else { self.sleep.set(minutes, Instant::now()) };
				json!(if minutes > 0 && self.settings.sleep_action == SleepAction::Close { format!("{text}: {}", patois::t("Close BlindRadio")) } else { text })
			}
			"record" => {
				self.record(&mut out);
				said(out)
			}
			"record_pause" => {
				if !self.tuner.is_recording() {
					say(&mut out, patois::t("Not recording"));
				} else {
					let pause = !self.tuner.recording_paused();
					self.tuner.set_recording_paused(pause);
					say(&mut out, if pause { patois::t("Recording paused") } else { patois::t("Recording resumed") });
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
					Ok(p) => saved_event(&mut out, &fill(patois::t("Buffer saved: {path}"), "path", p.display())),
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
				// What was heard here stands in for a station that publishes no list.
				let mut heard = SessionHistory::default();
				if self.tuner.playing().is_some_and(|p| p.id == st.id) {
					heard = std::mem::take(&mut self.history);
					self.history.station_changed(&st.id);
					for item in heard.items().into_iter().rev() {
						self.history.title(Some(&item.title), item.played_at.unwrap_or_else(SystemTime::now));
					}
				}
				let sources = self.sources.clone();
				self.spawn(async move {
					let (kind, items) = history::view(sources.history(&st).await, &heard);
					let now = SystemTime::now();
					let rows: Vec<Value> = items
						.iter()
						.map(|i| {
							let row = i.played_at.map_or_else(|| i.title.clone(), |t| format!("{}, {}", i.title, history::ago(t, now)));
							json!({ "row": row, "title": i.title })
						})
						.collect();
					Done::Out(json!({ "k": "history", "name": st.name, "heading": history::heading(kind), "items": rows }))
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
					sort: sort_of(&arg),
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
			"chat" => {
				let (_, r) = self.receiver()?;
				let lines = r.chat.iter().flat_map(|c| &c.lines);
				json!({
					"lines": lines.map(|l| json!({ "seq": l.seq, "text": l.label() })).collect::<Vec<_>>(),
					"name": self.settings.receiver_name,
					"can_ask": r.can_ask(),
					"unit": r.unit(),
				})
			}
			"chat_write" => {
				let (st, _) = self.receiver()?;
				let name = arg["name"].as_str().unwrap_or_default().trim();
				if name != self.settings.receiver_name {
					self.settings.receiver_name = name.into();
					self.save_settings();
				}
				chat::write(&st.url, name, arg["text"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
				Value::Null
			}
			// A frequency to ask somebody else for.
			"chat_wish" => json!(self.receiver()?.1.wish(arg.as_str().unwrap_or_default()).ok_or_else(|| patois::t("Enter a frequency"))?),
			"receiver_seek" => self.seek_receiver(&arg)?,
			// What is scheduled on the frequencies the playing receiver covers.
			"frequencies" => {
				let (_, r) = self.receiver()?;
				let (reach, text) = (r.low_hz..=r.high_hz, arg["text"].as_str().unwrap_or_default().to_string());
				let (on_now, seq, sources) = (arg["now"].as_bool().unwrap_or(true), arg["seq"].clone(), self.sources.clone());
				self.spawn(async move {
					Done::Out(match sources.broadcasts().await {
						Ok(all) => {
							let found = frequencies::search(&all, &text, reach, on_now.then(frequencies::utc_now));
							let rows: Vec<Value> = found
								.iter()
								.take(FREQUENCY_ROWS)
								.map(|b| json!({ "label": b.label(), "hz": b.hz, "mode": b.mode }))
								.collect();
							json!({ "k": "frequencies", "seq": seq, "count": found.len(), "rows": rows })
						}
						Err(e) => json!({ "k": "frequencies", "seq": seq, "error": fill(patois::t("Schedules not loaded: {error}"), "error", e) }),
					})
				});
				Value::Null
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
				let tuned = self.tuned_station()?;
				let added = !self.library.is_favorite_station(&tuned);
				if added {
					self.library.toggle_favorite(&tuned);
					self.save_library();
				}
				json!(added)
			}
			// The receiver tuned as now: to file in a list, or for its address.
			"receiver_station" => json!(self.tuned_station()?),
			"cancel_detection" => {
				self.cancel_scan();
				Value::Null
			}
			"replace_stream" => {
				let original = station(&arg["original"])?;
				let url = arg["url"].as_str().filter(|url| !url.is_empty()).ok_or_else(|| patois::t("No stream address"))?;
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
						Ok(user) => fill(patois::t("ListenBrainz token works, user {user}"), "user", user),
						Err(e) => format!("ListenBrainz: {e}"),
					};
					Done::Out(json!({ "k": "say", "text": text }))
				});
				Value::Null
			}
			"eq_save" => {
				let name = arg.as_str().unwrap_or_default().trim().to_string();
				if name.is_empty() {
					return Err(patois::t("No name"));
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
				let p = eq.saved.iter().find(|p| p.name == name).cloned().ok_or_else(|| patois::t("No such preset"))?;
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
			"sorts" => Value::Array(SortField::ALL.iter().enumerate().map(|(i, s)| json!({ "i": i, "name": s.label() })).collect()),
			"browse" => match arg["id"].as_str().or(arg.as_str()) {
				None => nodes_json(&self.browse_roots()),
				Some(id) => {
					let (id, sort) = (id.to_string(), sort_of(&arg));
					let (sources, order) = (self.sources.clone(), self.settings.browse_order.get(&id).cloned());
					self.spawn(async move {
						Done::Out(match sources.children(&id, sort).await {
							Ok(mut nodes) => {
								order_folders(&mut nodes, order.as_ref());
								json!({ "k": "browse", "id": id, "nodes": nodes_json(&nodes) })
							}
							Err(e) => json!({ "k": "browse", "id": id, "error": e.to_string() }),
						})
					});
					Value::Null
				}
			},
			// The user's own order of one level's folders.
			"browse_order" => {
				let ids = arg["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(String::from)).collect();
				self.settings.browse_order.insert(arg["id"].as_str().unwrap_or_default().into(), ids);
				self.save_settings();
				Value::Null
			}
			// A directory's folder with everything under it, as a playlist.
			"browse_export" => {
				let (id, name, sort) = (arg["id"].as_str().ok_or("id")?.to_string(), arg["name"].clone(), sort_of(&arg));
				let sources = self.sources.clone();
				self.spawn(async move {
					Done::Out(match sources.tree_up_to(&id, sort, ADD_CAP).await {
						Ok((stations, folders)) if stations.is_empty() && folders.is_empty() => json!({ "k": "say", "text": patois::t("Nothing to export") }),
						Ok((stations, folders)) => json!({ "k": "browse_export", "name": name, "text": import::m3u_tree_text(&stations, &folders) }),
						Err(e) => json!({ "k": "say", "text": fill(patois::t("Not exported: {error}"), "error", e) }),
					})
				});
				Value::Null
			}
			// The switches of Settings: directories, then networks.
			"directories" => {
				let rows = |nodes: Vec<Node>, network: bool| {
					nodes.into_iter().filter_map(move |n| match n {
						Node::Folder { id, name } => Some(json!({ "id": id, "name": name, "network": network })),
						_ => None,
					})
				};
				Value::Array(rows(Sources::directories(), false).chain(rows(networks::folders(), true)).collect())
			}
			"starter" => {
				self.get_starter();
				Value::Null
			}
			"language" => {
				patois::set_locale(arg.as_str().unwrap_or_default());
				self.library.ensure_custom();
				Value::Null
			}
			"settings" => serde_json::to_value(&self.settings).map_err(|e| e.to_string())?,
			"set_settings" => {
				let mut s: Settings = serde_json::from_value(arg).map_err(|e| e.to_string())?;
				s.buffers = s.buffers.clamped();
				s.timeshift.seek_step_seconds = s.timeshift.seek_step_seconds.clamp(5, 60);
				self.settings = keep_own(s, &self.settings);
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
				let s: StationSettings = serde_json::from_value(arg["settings"].clone()).map_err(|e| e.to_string())?;
				if s == StationSettings::default() {
					self.settings.station_overrides.remove(&id);
				} else {
					self.settings.station_overrides.insert(id, s);
				}
				self.save_settings();
				self.refresh_sound();
				Value::Null
			}
			"schedules" => {
				let now = unix_now();
				let mut rows = serde_json::to_value(&self.settings.schedules).map_err(|e| e.to_string())?;
				for (row, e) in rows.as_array_mut().into_iter().flatten().zip(&self.settings.schedules) {
					// The one under way, else the next to come.
					row["next"] = json!(if e.is_due(now) { e.occurrence_at(now) } else { e.next_after(now) });
				}
				rows
			}
			"schedule_set" => {
				let e: ScheduledRecording = serde_json::from_value(arg).map_err(|e| e.to_string())?;
				let old = self.settings.schedules.iter_mut().find(|old| old.id == e.id).ok_or_else(|| patois::t("No such schedule"))?;
				*old = e;
				self.save_settings();
				Value::Null
			}
			// The stations to choose from when a schedule is edited.
			"schedule_stations" => {
				let mut seen = HashSet::new();
				let playing = self.tuner.playing().cloned();
				let all = playing.into_iter().chain(self.library.all_favorites()).chain(self.library.recent.clone());
				json!(all.filter(|s| seen.insert(s.id.clone())).collect::<Vec<_>>())
			}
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

/// Puts a value into a translated text: `{name}` in it.
fn fill(text: String, name: &str, value: impl std::fmt::Display) -> String {
	text.replace(&format!("{{{name}}}"), &value.to_string())
}

fn say(out: &mut Vec<Value>, text: String) {
	out.push(json!({ "k": "say", "text": text }));
}

/// Said even when the app is not on screen.
fn warn(out: &mut Vec<Value>, text: &str) {
	out.push(json!({ "k": "warn", "text": text }));
}

/// A file was written: said, and Android's media index learns of it.
fn saved_event(out: &mut Vec<Value>, text: &str) {
	// The words before it depend on the language.
	let path = text.find('/').map(|at| text[at..].to_string());
	out.push(json!({ "k": "saved", "text": text, "paths": path.into_iter().collect::<Vec<_>>() }));
}

/// `new` from a settings screen that may have been open for hours, with what has commands of its
/// own as it is now: a schedule done or a volume set since then stays.
fn keep_own(new: Settings, now: &Settings) -> Settings {
	let now = now.clone();
	Settings {
		volume: now.volume,
		muted: now.muted,
		speed: now.speed,
		eq: now.eq,
		last_station: now.last_station,
		main_list: now.main_list,
		starter_etag: now.starter_etag,
		station_overrides: now.station_overrides,
		schedules: now.schedules,
		browse_order: now.browse_order,
		recent_searches: now.recent_searches,
		..new
	}
}

/// `{"sort": index in SortField::ALL, "reverse": true}`. Names go from A to Z and numbers and
/// dates from the top; `reverse` turns that around.
fn sort_of(arg: &Value) -> Sort {
	use SortField::*;
	let sort = match arg["sort"].as_u64().and_then(|i| SortField::ALL.get(i as usize)) {
		Some(&field) => Sort {
			field,
			reverse: matches!(
				field,
				Votes | ClickCount | ClickTrend | Bitrate | LastCheckOk | LastCheckTime | ClickTimestamp | ChangeTimestamp
			),
		},
		None => Sort::default(),
	};
	Sort { reverse: sort.reverse != arg["reverse"].as_bool().unwrap_or_default(), ..sort }
}

/// Puts a level's folders in the user's order. Folders it does not name follow in the source's
/// order, and every other row keeps its place.
fn order_folders(nodes: &mut [Node], want: Option<&Vec<String>>) {
	let Some(want) = want else { return };
	let slots: Vec<usize> = (0..nodes.len()).filter(|&i| matches!(nodes[i], Node::Folder { .. })).collect();
	let mut folders: Vec<Node> = slots.iter().map(|&i| nodes[i].clone()).collect();
	folders.sort_by_key(|n| match n {
		Node::Folder { id, .. } => want.iter().position(|w| w == id).unwrap_or(usize::MAX),
		_ => usize::MAX,
	});
	for (slot, folder) in slots.into_iter().zip(folders) {
		nodes[slot] = folder;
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

/// `Native.init(context, dataDir, language)`, such as `pl-PL`: the engine handle, or 0 with nothing started.
///
/// # Safety
/// Called by the JVM only, on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_serrebi_blindradio_Native_init(
	env: Env,
	_class: Obj,
	context: Obj,
	dir: Obj,
	language: Obj,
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
		patois::set_default_domain(env!("CARGO_PKG_NAME"));
		patois::set_locale(&String::from_utf8_lossy(&read_bytes(env, language)));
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
		"chat": r.chat.is_some(),
		"refused": r.refused,
		"shared": r.kind.is_shared(),
		"code": r.pi,
		"distance": r.distance,
		"stereo": r.stereo.filter(|_| r.is_fm()),
		"can_seek": r.can_seek(),
		"bands": r.bands.iter().map(|b| &b.name).collect::<Vec<_>>(),
		"band": r.band,
		"programmes": r.programmes,
		"programme": r.programme,
		"edges": r.edges().filter(|_| !r.kind.is_shared()).map(|(low, high)| [low, high]),
		"antennas": r.antennas,
		"antenna": r.antenna,
		"filters": r.filters.iter().map(|(name, on)| json!({ "name": name, "on": on })).collect::<Vec<_>>(),
		"directory": !r.kind.is_shared() && r.low_hz < SHORTWAVE_END,
		"savable": r.link().is_some(),
		"mode": r.mode.map(|m| m.id),
		"modes": r.modes.iter().map(|m| json!({ "id": m.id, "name": m.label() })).collect::<Vec<_>>(),
		"steps": r.steps(),
		"widths": r.widths().into_iter().map(width_text).collect::<Vec<_>>(),
		"width": r.chosen_width().map(width_text),
		"squelches": if r.kind == Kind::OpenWebRx { SQUELCH.step_by(5).collect() } else { Vec::new() },
		"squelch": r.squelch,
		"decoders": r.decoders.iter().map(|d| json!({ "id": d.id, "name": d.label() })).collect::<Vec<_>>(),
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
		assert_eq!(sort_of(&json!({ "sort": 1 })), Sort { field: SortField::Name, reverse: false });
		assert_eq!(sort_of(&json!({ "sort": 1, "reverse": true })), Sort { field: SortField::Name, reverse: true });
		assert_eq!(sort_of(&json!({ "sort": 2 })), Sort { field: SortField::Votes, reverse: true });
		assert_eq!(sort_of(&json!({ "sort": -1 })), Sort::default());
	}

	#[test]
	fn folders_follow_the_users_order_and_other_rows_stay() {
		let folder = |id: &str| Node::Folder { id: id.into(), name: id.into() };
		let more = || Node::LoadMore { id: "m".into() };
		let mut nodes = vec![folder("a"), more(), folder("b"), folder("c")];
		order_folders(&mut nodes, None);
		assert_eq!(nodes[0], folder("a"));
		order_folders(&mut nodes, Some(&vec!["c".into(), "gone".into(), "a".into()]));
		assert_eq!(nodes, [folder("c"), more(), folder("a"), folder("b")]);
	}

	#[test]
	fn an_old_settings_screen_keeps_newer_schedules() {
		let now = Settings { schedules: vec![ScheduledRecording::default()], volume: 0.5, ..Settings::default() };
		let kept = keep_own(Settings { fm_sound: false, ..Settings::default() }, &now);
		assert!(!kept.fm_sound);
		assert_eq!((kept.schedules.len(), kept.volume), (1, 0.5));
	}

	/// Without it the app is English whatever the phone is set to.
	#[test]
	fn polish_is_in_the_library() {
		assert!(patois::available_locales(env!("CARGO_PKG_NAME")).contains(&"pl"));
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
