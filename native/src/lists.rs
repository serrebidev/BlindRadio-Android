//! Library operations: the lists, their folders, moving and filing stations,
//! import and export. A place is `{"list": id, "path": [folder indexes]}`, where
//! the list is Favorites, Recent, All Lists or a collection id.

use blindradio_core::import::{self, ImportTarget, PlaylistFile};
use blindradio_core::library::{Folder, Refreshed, StationDest};
use blindradio_core::sources::{ADD_CAP, Sort};
use blindradio_core::station::Station;
use serde_json::{Value, json};

use crate::{ALL, Core, Done, FAVORITES, FolderRead, RECENT, fill};

pub struct Place {
	pub list: String,
	pub path: Vec<usize>,
}

impl Place {
	pub fn of(v: &Value) -> Result<Place, String> {
		Ok(Place {
			list: v["list"].as_str().ok_or_else(|| patois::t("No list"))?.to_string(),
			path: v["path"]
				.as_array()
				.map(|a| a.iter().filter_map(|i| i.as_u64().map(|i| i as usize)).collect())
				.unwrap_or_default(),
		})
	}

	/// Whether `folder` sits directly in this place.
	fn is_parent_of(&self, folder: &Place) -> bool {
		self.list == folder.list && folder.path.split_last().is_some_and(|(_, parent)| parent == self.path)
	}
}

fn place_json(list: &str, path: &[usize]) -> Value {
	json!({ "list": list, "path": path })
}

fn dest(p: &Place) -> Option<StationDest> {
	match p.list.as_str() {
		RECENT | ALL => None,
		FAVORITES => Some(StationDest::Favorites(p.path.clone())),
		id => Some(StationDest::Collection { id: id.to_string(), path: p.path.clone() }),
	}
}

fn rows_under(list: &str, path: &[usize], stations: &[Station], folders: &[Folder], rows: &mut Vec<Value>) {
	rows.extend(stations.iter().enumerate().map(|(i, s)| json!({ "t": "station", "s": s, "i": i, "place": place_json(list, path) })));
	for (i, f) in folders.iter().enumerate() {
		rows_under(list, &[path, &[i]].concat(), &f.stations, &f.folders, rows);
	}
}

/// A typed or pasted stream address. Copies from web pages carry quotes and invisible characters
/// around it; `sdr://` is a SpyServer.
pub(crate) fn stream_url(text: &str) -> Result<String, String> {
	let url = text.trim_start_matches(|c: char| !c.is_ascii_alphabetic()).trim_end_matches(|c: char| c.is_whitespace() || c == '"');
	let known = ["http://", "https://", "sdr://"].iter().any(|scheme| url.to_ascii_lowercase().starts_with(scheme));
	known.then(|| url.to_string()).ok_or_else(|| "Enter an address that starts with http://, https:// or sdr://".into())
}

impl Core {
	/// A list's flat station order, as the desktop dial plays it.
	pub(crate) fn main_list(&self) -> (String, String, Vec<Station>) {
		let lib = &self.library;
		match self.settings.main_list.as_deref() {
			Some(ALL) => {
				return (ALL.into(), "All Lists".into(), lib.collections.iter().flat_map(|c| c.all_stations()).collect());
			}
			Some(FAVORITES) => return (FAVORITES.into(), "Favorites".into(), lib.all_favorites()),
			Some(RECENT) => return (RECENT.into(), "Recent".into(), lib.recent.clone()),
			_ => {}
		}
		let chosen = self
			.settings
			.main_list
			.as_deref()
			.and_then(|id| lib.collections.iter().find(|c| c.id == id))
			.or_else(|| lib.collections.iter().find(|c| c.name.eq_ignore_ascii_case(import::STARTER_COLLECTION)))
			.or_else(|| lib.collections.iter().find(|c| !c.all_stations().is_empty()));
		match chosen {
			Some(c) => {
				let stations = c.all_stations();
				let stations = if c.flat_view.unwrap_or(self.settings.expand_dial_folders) {
					c.flat_indices(&stations).into_iter().map(|i| stations[i].clone()).collect()
				} else {
					stations
				};
				(c.id.clone(), c.name.clone(), stations)
			}
			None => (FAVORITES.into(), "Favorites".into(), lib.all_favorites()),
		}
	}

	fn main_json(&self) -> Value {
		let (id, name, stations) = self.main_list();
		// Where the list opens: the station playing, else the one from last time.
		let current = self.tuner.playing().or(self.remembered.as_ref()).map(|s| s.id.clone());
		json!({
			"id": id, "name": name, "stations": stations, "current": current,
			// A playlist with an explicit view uses the level API for exact row locations.
			"flat": self.library.collections.iter().find(|c| c.id == id)
				.and_then(|c| c.flat_view).is_none() && self.settings.expand_dial_folders,
		})
	}

	/// One level of a list: its stations, then its folders (the desktop tree's order).
	fn level(&self, p: &Place) -> Result<Value, String> {
		let lib = &self.library;
		let folder_rows = |folders: &[Folder], list: &str| -> Vec<Value> {
			folders
				.iter()
				.enumerate()
				.map(|(i, f)| {
					let mut path = p.path.clone();
					path.push(i);
					json!({ "t": "lib", "name": f.name, "place": place_json(list, &path), "count": f.all_stations().len() })
				})
				.collect()
		};
		let (title, stations, folders): (String, Vec<Station>, Vec<Value>) = match p.list.as_str() {
			RECENT => (patois::t("Recent"), lib.recent.clone(), Vec::new()),
			ALL => (
				patois::t("All Lists"),
				Vec::new(),
				lib.collections
					.iter()
					.map(|c| json!({ "t": "lib", "name": c.name, "place": place_json(&c.id, &[]), "count": c.all_stations().len(), "list": true }))
					.collect(),
			),
			FAVORITES if p.path.is_empty() => (patois::t("Favorites"), lib.favorites.clone(), folder_rows(&lib.fav_folders, FAVORITES)),
			FAVORITES => {
				let f = lib.fav_folder_at(&p.path).ok_or_else(|| patois::t("No such folder"))?;
				(f.name.clone(), f.stations.clone(), folder_rows(&f.folders, FAVORITES))
			}
			id => {
				let c = lib.collections.iter().find(|c| c.id == id).ok_or_else(|| patois::t("No such list"))?;
				if p.path.is_empty() {
					if c.flat_view == Some(true) {
						let stations = c.all_stations();
						let rows: Vec<_> = c.flat_indices(&stations).into_iter().filter_map(|i| {
							let (path, local) = c.station_location(i)?;
							Some(json!({ "t": "station", "s": stations[i], "i": local, "place": place_json(id, &path) }))
						}).collect();
						return Ok(json!({ "title": c.name, "rows": rows }));
					}
					(c.name.clone(), c.stations.clone(), folder_rows(&c.folders, id))
				} else {
					let f = c.folder_at(&p.path).ok_or_else(|| patois::t("No such folder"))?;
					(f.name.clone(), f.stations.clone(), folder_rows(&f.folders, id))
				}
			}
		};
		let mut rows: Vec<Value> = stations.iter().enumerate().map(|(i, s)| json!({ "t": "station", "s": s, "i": i })).collect();
		rows.extend(folders);
		Ok(json!({ "title": title, "rows": rows }))
	}

	/// Every station of a place and its folders as rows of `level`, each with where it is.
	fn stations_under(&self, p: &Place) -> Result<Vec<Value>, String> {
		if p.list == ALL {
			let lists = self.library.collections.iter().map(|c| self.stations_under(&Place { list: c.id.clone(), path: Vec::new() }));
			return Ok(lists.collect::<Result<Vec<_>, _>>()?.concat());
		}
		let (_, stations, folders) = self.tree_under(p)?;
		let mut rows = Vec::new();
		rows_under(&p.list, &p.path, &stations, &folders, &mut rows);
		Ok(rows)
	}

	fn stations_mut(&mut self, p: &Place) -> Option<&mut Vec<Station>> {
		match p.list.as_str() {
			RECENT => Some(&mut self.library.recent),
			ALL => None,
			FAVORITES => self.library.fav_stations_at_mut(&p.path),
			id => self.library.collection_mut(id)?.stations_at_mut(&p.path),
		}
	}

	/// What a place holds, for export: its name, loose stations, folders.
	/// All Lists holds each collection as a folder.
	fn tree_under(&self, p: &Place) -> Result<(String, Vec<Station>, Vec<Folder>), String> {
		let lib = &self.library;
		let of = |f: &Folder| (f.name.clone(), f.stations.clone(), f.folders.clone());
		Ok(match p.list.as_str() {
			RECENT => (patois::t("Recent"), lib.recent.clone(), Vec::new()),
			ALL => (
				patois::t("All Lists"),
				Vec::new(),
				lib.collections
					.iter()
					.map(|c| Folder { name: c.name.clone(), stations: c.stations.clone(), folders: c.folders.clone(), origin: None })
					.collect(),
			),
			FAVORITES if p.path.is_empty() => (patois::t("Favorites"), lib.favorites.clone(), lib.fav_folders.clone()),
			FAVORITES => of(lib.fav_folder_at(&p.path).ok_or_else(|| patois::t("No such folder"))?),
			id => {
				let c = lib.collections.iter().find(|c| c.id == id).ok_or_else(|| patois::t("No such list"))?;
				match p.path.is_empty() {
					true => (c.name.clone(), c.stations.clone(), c.folders.clone()),
					false => of(c.folder_at(&p.path).ok_or_else(|| patois::t("No such folder"))?),
				}
			}
		})
	}

	fn add_to(&mut self, p: &Place, s: &Station) -> bool {
		match p.list.as_str() {
			RECENT | ALL => false,
			FAVORITES => self.library.add_favorite_to(&p.path, s),
			id => self.library.add_to_collection_folder(id, &p.path, s),
		}
	}

	/// A destination as Add to list names it: `Favorites`, `Jazz > Late night`.
	fn dest_name(&self, at: &StationDest) -> String {
		self.library.destinations().into_iter().find(|(_, d)| d == at).map(|(name, _)| name).unwrap_or_default()
	}

	/// A Browse folder's read came back: file it.
	pub(crate) fn filed(&mut self, at: StationDest, mut folder: Folder, got: blindradio_core::Result<(Vec<Station>, Vec<Folder>)>) -> String {
		let (stations, folders) = match got {
			Ok(tree) => tree,
			Err(e) => return format!("{}: {e}", patois::t("Not saved")),
		};
		(folder.stations, folder.folders) = (stations, folders);
		let count = folder.all_stations().len();
		if count == 0 {
			return patois::t("Nothing to add");
		}
		match self.library.add_folder_to(&at, folder) {
			Some(n) => {
				self.save_library();
				let tail = if count >= ADD_CAP { patois::t(", stopped there") } else { String::new() };
				format!("{}{tail}", fill(fill(patois::t("Added {count} to {list}"), "count", n), "list", self.dest_name(&at)))
			}
			None => patois::t("Not saved"),
		}
	}

	/// Update from Directory came back: new stations in, changed addresses followed, nothing out.
	/// A directory that answers with nothing is down or switched off, never a reason to empty it.
	pub(crate) fn updated(&mut self, done: Vec<FolderRead>, one: Option<String>) -> String {
		let (mut total, mut folders, mut missed) = (Refreshed::default(), 0, 0);
		for (at, origin, got) in done {
			let up = match got {
				Ok((stations, sub)) if !stations.is_empty() || !sub.is_empty() => Folder { stations, folders: sub, ..Folder::default() },
				_ => {
					missed += 1;
					continue;
				}
			};
			match self.library.refresh_folder(&at, &origin, &up) {
				Some(r) => {
					total = total.plus(r);
					folders += 1;
				}
				None => missed += 1,
			}
		}
		self.save_library();
		// Nothing was read: "already up to date" would be a guess.
		if folders == 0 {
			return {
				let text = patois::t("Directory not reached");
				one.map_or(text.clone(), |name| format!("{name}: {text}"))
			};
		}
		let counts = if total.any() { fill(fill(patois::t("{added} added, {updated} changed"), "added", total.added), "updated", total.updated) } else { patois::t("already up to date") };
		let tail = if missed > 0 { fill(patois::t(", {n} not reached"), "n", missed) } else { String::new() };
		match one {
			Some(name) => format!("{name}: {counts}{tail}"),
			None => format!("{}: {counts}{tail}", fill(patois::t("Updated {n} folders"), "n", folders)),
		}
	}

	pub(crate) fn list_op(&mut self, op: &str, arg: Value) -> Result<Value, String> {
		let station = |v: &Value| serde_json::from_value::<Station>(v.clone()).map_err(|e| e.to_string());
		let place = || Place::of(&arg["place"]);
		let v = match op {
			"lists" => {
				let mut out = vec![
					json!({ "id": FAVORITES, "name": patois::t("Favorites") }),
					json!({ "id": RECENT, "name": patois::t("Recent") }),
					json!({ "id": ALL, "name": patois::t("All Lists") }),
				];
				out.extend(self.library.collections.iter().map(|c| json!({ "id": c.id, "name": c.name, "collection": true })));
				Value::Array(out)
			}
			"main" => self.main_json(),
			"set_main" => {
				self.settings.main_list = arg.as_str().map(String::from);
				self.save_settings();
				self.main_json()
			}
			"playlist_view" | "toggle_playlist_view" => {
				let id = arg["id"].as_str().ok_or_else(|| patois::t("No list"))?;
				let default = arg["legacy_main"].as_bool().unwrap_or(false) && self.settings.expand_dial_folders;
				match self.library.collection_mut(id) {
					Some(c) if op == "toggle_playlist_view" => {
						let flat = !c.flat_view.unwrap_or(default);
						c.flat_view = Some(flat);
						self.save_library();
						json!(flat)
					}
					Some(c) => json!(c.flat_view.unwrap_or(default)),
					None => Value::Null,
				}
			}
			"level" => self.level(&Place::of(&arg)?)?,
			"stations_under" => Value::Array(self.stations_under(&Place::of(&arg)?)?),
			"is_fav" => json!(self.library.is_favorite_station(&station(&arg)?)),
			"in_library" => json!(self.library.holds_station(&station(&arg)?.id)),
			"fav" => {
				let now = self.library.toggle_favorite(&station(&arg)?);
				self.save_library();
				json!(now)
			}
			// The flat main list: by id, as the desktop deletes from its dial.
			"remove" => {
				let st = station(&arg["station"])?;
				match arg["list"].as_str() {
					Some(FAVORITES) => self.library.remove_favorite(&st.id),
					Some(RECENT) => self.library.recent.retain(|s| s.id != st.id),
					Some(ALL) | None => return Err(patois::t("Pick one list to delete from")),
					Some(list) => self.library.remove_from_collection(list, &st.id),
				}
				self.save_library();
				self.main_json()
			}
			"remove_at" => {
				let (p, i) = (place()?, arg["index"].as_u64().ok_or("index")? as usize);
				let v = self.stations_mut(&p).ok_or_else(|| patois::t("Cannot delete here"))?;
				// A sync can have moved it while the question was open.
				if v.get(i).is_none_or(|s| Some(s.id.as_str()) != arg["id"].as_str()) {
					return Err(patois::t("The list has changed. Try again."));
				}
				v.remove(i);
				self.save_library();
				Value::Null
			}
			"move" => {
				let (p, i, up) = (place()?, arg["index"].as_u64().ok_or("index")? as usize, arg["up"].as_bool().unwrap_or(true));
				let v = self.stations_mut(&p).ok_or_else(|| patois::t("Cannot move here"))?;
				let j = if up { i.checked_sub(1) } else { Some(i + 1).filter(|&j| j < v.len()) };
				let at = match j {
					Some(j) if i < v.len() => {
						v.swap(i, j);
						j
					}
					_ => i,
				};
				self.save_library();
				json!(at)
			}
			"add_to" => {
				let (p, s) = (place()?, station(&arg["station"])?);
				let added = self.add_to(&p, &s);
				self.save_library();
				json!(added)
			}
			"paste" => {
				let (p, s) = (place()?, station(&arg["station"])?);
				// A cut leaves first: the list already holding it would refuse a move within itself.
				let cut = Place::of(&arg["cut"]["place"]).ok().map(|from| (from, arg["cut"]["index"].as_u64().unwrap_or(u64::MAX) as usize));
				let taken = cut.as_ref().and_then(|(from, i)| {
					let v = self.stations_mut(from)?;
					v.get(*i).is_some_and(|x| x.id == s.id).then(|| v.remove(*i))
				});
				let added = self.add_to(&p, &s);
				if !added
					&& let (Some(back), Some((from, i))) = (taken, &cut)
					&& let Some(v) = self.stations_mut(from)
				{
					v.insert((*i).min(v.len()), back);
				}
				self.save_library();
				json!(added)
			}
			// Every station of a list or folder, without its folders. The number added.
			"add_all" => {
				let p = place()?;
				let (_, mut stations, folders) = self.tree_under(&Place::of(&arg["from"])?)?;
				stations.extend(folders.iter().flat_map(Folder::all_stations));
				let added = stations.iter().filter(|s| self.add_to(&p, s)).count();
				self.save_library();
				json!(added)
			}
			// A whole folder, everything under it, copied or moved into another list or folder.
			"folder_paste" => {
				let (from, to, cut) = (Place::of(&arg["from"])?, place()?, arg["cut"].as_bool().unwrap_or(false));
				if from.list == to.list && to.path.starts_with(&from.path) {
					return Err(patois::t("A folder cannot go inside itself"));
				}
				// Already there: it would merge into itself, and a cut would then delete it.
				if to.is_parent_of(&from) {
					return Ok(json!(false));
				}
				let (src, dst) = (dest(&from).ok_or_else(|| patois::t("Cannot copy from here"))?, dest(&to).ok_or_else(|| patois::t("Cannot paste here"))?);
				let folder = self.library.folder_snapshot(&src).ok_or_else(|| patois::t("No such folder"))?;
				// Its place is by number: another folder can have moved there since the copy.
				if arg["from"]["name"].as_str() != Some(folder.name.as_str()) {
					return Err(patois::t("The list has changed. Copy the folder again."));
				}
				let added = self.library.add_folder_to(&dst, folder).is_some();
				if added && cut {
					match from.list.as_str() {
						FAVORITES => self.library.remove_fav_folder(&from.path),
						id => self.library.collection_mut(id).is_some_and(|c| c.remove_folder(&from.path)),
					};
				}
				self.save_library();
				json!(added)
			}
			// A Browse folder filed whole into a list, remembering where it came from.
			"add_folder" => {
				let at = dest(&place()?).ok_or_else(|| patois::t("Cannot add here"))?;
				let (key, name) = (arg["id"].as_str().ok_or("id")?.to_string(), arg["name"].as_str().unwrap_or_default().to_string());
				let sources = self.sources.clone();
				self.spawn(async move {
					let got = sources.tree_up_to(&key, Sort::default(), ADD_CAP).await;
					Done::Filed(at, Folder { name, origin: Some(key), ..Folder::default() }, got)
				});
				Value::Null
			}
			// Filed from a directory: Update from Directory applies.
			"origin" => json!(dest(&place()?).and_then(|d| self.library.origin_at(&d)).is_some()),
			// Update from Directory: this folder, or with no place every linked folder.
			"update_folders" => {
				let jobs = match arg.get("place") {
					Some(_) => {
						let at = dest(&place()?).ok_or_else(|| patois::t("Not a folder"))?;
						let origin = self.library.origin_at(&at).ok_or_else(|| patois::t("Not filed from a directory"))?;
						vec![(at, origin)]
					}
					None => self.library.linked_folders(),
				};
				if jobs.is_empty() {
					return Err(patois::t("No folders filed from a directory"));
				}
				let one = (jobs.len() == 1).then(|| self.dest_name(&jobs[0].0));
				let message = fill(patois::t("Updating {name}"), "name", one.clone().unwrap_or_else(|| patois::t("directory folders")));
				let sources = self.sources.clone();
				self.spawn(async move {
					let mut done = Vec::new();
					for (at, origin) in jobs {
						let got = sources.tree_up_to(&origin, Sort::default(), ADD_CAP).await;
						done.push((at, origin, got));
					}
					Done::Updated(done, one)
				});
				json!(message)
			}
			"destinations" => Value::Array(
				self.library
					.destinations()
					.into_iter()
					.map(|(name, d)| match d {
						StationDest::Favorites(path) => json!({ "name": name, "place": place_json(FAVORITES, &path) }),
						StationDest::Collection { id, path } => json!({ "name": name, "place": place_json(&id, &path) }),
					})
					.collect(),
			),
			"folder_new" => {
				let (p, name) = (place()?, arg["name"].as_str().map_or_else(|| patois::t("New folder"), str::to_owned));
				let made = match p.list.as_str() {
					RECENT | ALL => None,
					FAVORITES => self.library.add_fav_folder(&p.path, &name),
					id => self.library.collection_mut(id).and_then(|c| c.add_folder(&p.path, &name)),
				};
				self.save_library();
				json!(made.is_some())
			}
			"folder_rename" => {
				let (p, name) = (place()?, arg["name"].as_str().unwrap_or_default().to_string());
				let ok = match p.list.as_str() {
					FAVORITES => self.library.rename_fav_folder(&p.path, &name),
					id => self.library.collection_mut(id).is_some_and(|c| c.rename_folder(&p.path, &name)),
				};
				self.save_library();
				json!(ok)
			}
			"folder_delete" => {
				let p = place()?;
				if arg["name"].as_str() != Some(self.tree_under(&p)?.0.as_str()) {
					return Err(patois::t("The list has changed. Try again."));
				}
				let ok = match p.list.as_str() {
					FAVORITES => self.library.remove_fav_folder(&p.path),
					id => self.library.collection_mut(id).is_some_and(|c| c.remove_folder(&p.path)),
				};
				self.save_library();
				json!(ok)
			}
			"folder_move" => {
				let (p, up) = (place()?, arg["up"].as_bool().unwrap_or(true));
				let moved = match p.list.as_str() {
					FAVORITES => self.library.move_fav_folder(&p.path, up),
					id => self.library.collection_mut(id).and_then(|c| c.move_folder(&p.path, up)),
				};
				self.save_library();
				json!(moved.map(|path| place_json(&p.list, &path)))
			}
			"list_new" => {
				let id = self.library.create_collection(&arg.as_str().map_or_else(|| patois::t("New list"), str::to_owned));
				self.save_library();
				json!(id)
			}
			"list_rename" => {
				let r = self.library.rename_collection(arg["id"].as_str().unwrap_or_default(), arg["name"].as_str().unwrap_or_default());
				self.save_library();
				r.map_err(|e| e.to_string())?;
				Value::Null
			}
			"list_delete" => {
				let id = arg.as_str().unwrap_or_default();
				self.library.delete_collection(id).map_err(|e| e.to_string())?;
				if self.settings.main_list.as_deref() == Some(id) {
					self.settings.main_list = None;
					self.save_settings();
				}
				self.save_library();
				Value::Null
			}
			"list_move" => {
				let ok = self.library.move_collection(arg["id"].as_str().unwrap_or_default(), arg["up"].as_bool().unwrap_or(true));
				self.save_library();
				json!(ok)
			}
			"edit" => {
				let id = arg["id"].as_str().ok_or("id")?;
				let url = stream_url(arg["url"].as_str().unwrap_or_default())?;
				let name = arg["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&url);
				let info = arg["info"].as_str().filter(|i| !i.trim().is_empty());
				if let Some(playing) = self.tuner.playing().filter(|s| s.id == id) {
					// It plays on from the old address; Play after Stop takes the new one.
					self.remembered = Some(playing.clone());
				}
				let copies = self
					.played
					.iter_mut()
					.chain(self.remembered.as_mut())
					.chain(self.settings.last_station.as_mut())
					.chain(self.settings.schedules.iter_mut().map(|e| &mut e.station));
				for st in copies.filter(|st| st.id == id) {
					st.name = name.to_string();
					st.url = url.clone();
					st.info = info.map(String::from);
				}
				let ok = self.library.update_station(id, name, &url, info);
				self.save_library();
				self.save_settings();
				json!(ok)
			}
			"add_custom" => {
				let url = stream_url(arg["url"].as_str().unwrap_or_default())?;
				let name = arg["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&url);
				// No place: Custom Stations.
				let st = match place().ok().and_then(|p| dest(&p)) {
					Some(at) => self.library.add_custom_to(name, &url, &at),
					None => self.library.add_custom(name, &url),
				};
				self.save_library();
				serde_json::to_value(st).map_err(|e| e.to_string())?
			}
			"import" => {
				let name = arg["name"].as_str().map_or_else(|| patois::t("Imported"), str::to_owned);
				let target = if arg["as_list"].as_bool().unwrap_or(false) {
					ImportTarget::Collection(name)
				} else {
					ImportTarget::CustomFolder(name)
				};
				let report = import::import_playlist_text(&mut self.library, arg["text"].as_str().unwrap_or_default(), None, target);
				self.save_library();
				json!(report.message())
			}
			"import_folder" => {
				// files: [{dirs: [subdirectory names], file: "Jazz.m3u", text}], read by the app.
				let files: Vec<PlaylistFile> = arg["files"]
					.as_array()
					.into_iter()
					.flatten()
					.filter_map(|f| {
						let dirs = f["dirs"].as_array().into_iter().flatten().filter_map(|d| d.as_str().map(String::from)).collect();
						PlaylistFile::new(dirs, f["file"].as_str()?, f["text"].as_str()?.to_string())
					})
					.collect();
				if files.is_empty() {
					return Err(patois::t("No playlists in this folder"));
				}
				let name = arg["name"].as_str().filter(|n| !n.is_empty()).map_or_else(|| patois::t("Imported"), str::to_owned);
				let target = match arg["as_list"].as_bool().unwrap_or(false) {
					true => ImportTarget::Collection(name),
					false => ImportTarget::CustomFolder(name),
				};
				let report = import::import_playlists(&mut self.library, files, target);
				self.save_library();
				json!(report.message())
			}
			"export" => {
				let (_, stations, folders) = self.tree_under(&Place::of(&arg)?)?;
				json!(import::m3u_tree_text(&stations, &folders))
			}
			"export_station" => json!(import::m3u_tree_text(&[station(&arg)?], &[])),
			"export_folder" => {
				// [{name: "Jazz.m3u", text}]: a file per top folder, the app writes them.
				let (name, stations, folders) = self.tree_under(&Place::of(&arg)?)?;
				let files: Vec<Value> = import::playlist_dir_files(&name, &stations, &folders)
					.into_iter()
					.map(|(name, text)| json!({ "name": name, "text": text }))
					.collect();
				json!({ "name": name, "files": files })
			}
			_ => return Err(format!("unknown op {op}")),
		};
		Ok(v)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn rows_of_folders_say_where_each_station_is() {
		let st = |id: &str| -> Station { serde_json::from_value(json!({ "id": id, "name": id, "url": "http://a", "source": "Custom" })).unwrap() };
		let late = Folder { name: "Late".into(), stations: vec![st("c")], ..Folder::default() };
		let jazz = Folder { name: "Jazz".into(), stations: vec![st("b")], folders: vec![late], ..Folder::default() };
		let mut rows = Vec::new();
		rows_under("my", &[2], &[st("a")], &[Folder::default(), jazz], &mut rows);
		let places: Vec<_> = rows.iter().map(|r| (r["s"]["id"].as_str().unwrap(), r["place"]["path"].to_string(), r["i"].as_u64())).collect();
		assert_eq!(places, [("a", "[2]".into(), Some(0)), ("b", "[2,1]".into(), Some(0)), ("c", "[2,1,0]".into(), Some(0))]);
	}

	#[test]
	fn a_folder_pasted_where_it_is_is_told_apart() {
		let at = |list: &str, path: &[usize]| Place::of(&place_json(list, path)).unwrap();
		assert!(at("a", &[]).is_parent_of(&at("a", &[2])));
		assert!(at("a", &[2]).is_parent_of(&at("a", &[2, 0])));
		assert!(!at("a", &[]).is_parent_of(&at("a", &[2, 0])));
		assert!(!at("b", &[]).is_parent_of(&at("a", &[2])));
		assert!(!at("a", &[]).is_parent_of(&at("a", &[])));
	}

	#[test]
	fn pasted_addresses_are_cleaned_and_checked() {
		assert_eq!(stream_url(" \u{feff}\"https://example.com/a\" ").unwrap(), "https://example.com/a");
		assert_eq!(stream_url("SDR://example.com:5555").unwrap(), "SDR://example.com:5555");
		for bad in ["", "example.com/a", "ftp://example.com/a"] {
			assert!(stream_url(bad).is_err(), "{bad}");
		}
	}
}
