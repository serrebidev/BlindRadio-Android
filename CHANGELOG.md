# Changelog

## 0.3.51

- Added Sportschau live under Networks, German. Each Bundesliga division has a Konferenz stream and nine individual match streams.

## 0.3.50

- New: BlindRadio is in Polish on a phone or TV set to Polish: every screen, and everything it says. On Android 13 and later you can pick the language in the system settings, Apps, BlindRadio, Language. Names that come from a directory or a station stay as they are there.
- FM-DX receivers: the frequency in the now-playing line follows a seek within seconds. Before, the old frequency could stay for ten seconds or longer on a station that scrolls words through its RDS text.
- Clearer messages when an update arrives damaged or a recording cannot be encoded.

## 0.3.49

This release brings the Android app to the same features and version as BlindRadio for desktop.

- Seek up and Seek down in Tune receiver are there for every receiver but digital radio: now also KiwiSDR, UberSDR, and OpenWebRX and FM-DX on AM, shortwave and narrow FM. There they go by signal strength, so a seek can stop on noise or pass a weak station.
- A seek stops on the next station and says its frequency. Before, it often went past stations. It now stops as soon as the receiver hears stereo or reads RDS. At the end of the band it says so.
- New: Find the best spot in Tune receiver tries a little to each side of the station you hear and stays where it is strongest, on FM, AM and shortwave. Press it again to stop and go back. Tune to this frequency does the same when you typed nothing new.
- New: Add frequency to a list in Tune receiver saves the receiver, on the frequency it is on, in any of your lists or folders.
- New: Copy stream address in Tune receiver copies an address that opens the receiver on that frequency.
- Add frequency to Favorites now works for FM-DX receivers and SpyServers too. A saved FM-DX receiver goes to its frequency when nobody else is listening. With others on it, it stays where they have it.
- New under Networks: Italian, German, Dutch, Danish, Norwegian, Finnish, Portuguese and Czech, 66 networks with 614 stations in all. Among them RAI, Radio 105 and RTL 102.5; the ARD broadcasters, Deutschlandfunk, ORF and SRF; NPO, VRT and Qmusic; DR, NRK, Yle, RTP and Český rozhlas. French also has RTS.
- Filter this list finds stations in the folders of a list too. Before, it looked only at the rows on screen.
- Go to the playing station opens the folder the station is in. Before, it said the station was not in the list.
- Tune receiver shows the signal, stereo and station of an FM-DX receiver as they change, not every three seconds.
- Mushroom FM and Mushroom Escape use their new address.

## 0.3.46

- New: Playing station details tells you about the station you hear, with its address, also when it is not on the screen. It is in Menu, Player, and in the actions of the now-playing line.

## 0.3.45

- New: Receiver chat in Tune receiver. Where a receiver has a chat, you can read what its listeners write and answer them. FM-DX, OpenWebRX and UberSDR receivers can have one. The button is there only where the owner has turned it on.
- Ask to tune writes a request into the message box, such as "Could someone tune to 98.5 MHz, please?". It is sent only when you press Send. This also works on receivers that do not let you tune: Tune receiver opens the chat there.
- New chat messages are spoken while the receiver plays and the app is on screen. Announce receiver chat messages in Settings turns that off.
- Your name on radio receivers in Settings is the name you write under. KiwiSDR receivers, which have no chat, show it in their list of listeners.
- KiwiSDR: about half of the receivers go through kiwisdr.com, which refuses you for some minutes if you connect often, such as when you move through a list. BlindRadio now connects less for each of them, and tells you when it is refused. It said only Unreachable.

## 0.3.43

This release brings the Android app to the same features and version as BlindRadio for desktop.

Radio receivers:

- Many more radio receivers you can tune yourself. Radio Receivers has folders by what you want to hear: FM Radio, FM Radio You Can Tune, AM and Shortwave, Digital Radio (DAB), and Aircraft, Marine and Two-Way. Each is sorted by country. SpyServers and about 80 UberSDR receivers are new.
- Receivers open much faster, and a country no longer waits for receivers that do not answer.
- Frequency directory in Tune receiver tells you what to listen to on shortwave. Type a station, a country, a language or a frequency, or go through what is on now. A pick tunes the receiver to it, in the right mode. The schedules are from EiBi.
- Seek up and Seek down in Tune receiver find the next FM station.
- Tune receiver has the bands of an OpenWebRX receiver and the programs of digital radio.
- Low and high cut move one side of the filter and keep the other. FM-DX receivers have antenna and tuner filters, where the owner lets listeners change them.
- Tune receiver is shorter: the filters, squelch, decoder and mono are behind More controls. The details also say the band, the station code, how far away the transmitter is, and stereo or mono.
- When you go from one KiwiSDR or UberSDR to another, the frequency stays the same.
- A receiver saved on a frequency opens on it, also when you left it right after tuning.
- Station details have a receiver's antenna, equipment and what its owner says about it.

Playing and recording:

- A recording goes on in the background when you play another station. Before, it ended.
- Scheduled recordings can be edited, and each row says its next start. Deleting one while it records ends the recording.
- After its first recording, a daily or weekly schedule no longer wakes the phone again and again until the next one.
- The sleep timer can close BlindRadio: Settings, Playback, When the sleep timer ends. You hear a warning 15 seconds before. While something records, BlindRadio stays open.
- With the time-shift buffer on, a phone call or another short sound no longer ends a recording. The station pauses and goes on where you left it.
- Play on a headset or remote resumes a paused station. Before, it stopped it.
- The station pauses when headphones are unplugged or disconnected, so it does not go on through the speaker.
- Scheduled recordings and alarms start on time when the phone has been still for a long time. Some could start several minutes late.
- When the sound moves to a device that needs a restart, such as some Bluetooth headphones, a recording of the station you hear is saved and you hear about it. A paused station stays silent.
- You hear it when a recording cannot be written, when the recorded station is lost, and when song recognition fails, for example because AudD refuses your token.
- Save the next song is new in Menu, Recording.
- Song recognition finds every song. With the choice to skip stations that send titles, it stopped after the first one. This uses more of your AudD allowance.
- Song history lists what you heard since you tuned in when a station publishes nothing. Pick a song to copy it.

Stations and lists:

- Lists has Play an address without saving.
- Add station by address asks where to put the station. Add station and Edit station can get the name from the station. An address with a mistake is refused, and what you typed stays.
- Editing a station also updates it in scheduled recordings and in what Play starts next.
- A station can have its own time-shift minutes, scrobbling, and equalizer preset you saved.
- Add all stations to a list copies every station of a list or folder into another one.
- Export as playlist file is now also for one station and for a folder in Browse. Play random station is in every station's actions.
- Folders in Browse can be moved up and down.
- Search and Browse have 19 sorts, up from 9, and Reverse order.
- Settings can turn off single networks, and turn all directories or networks on or off at once.
- Cutting a folder and pasting it back where it was no longer deletes it.
- After you pick an equalizer preset, moving one band keeps the others of that preset. Before, they jumped back.
- A daily or weekly schedule comes back after a recording that failed at once, and after an app update.
- Import and export no longer crash on TVs without a file picker.
- Play and Pause are named for what they do: a paused station offers Play.
- Load more in Browse stays when it fails, and you hear why. Before, the row went away.
- Exporting over a longer playlist file no longer leaves the end of the old one in it.
- Leaving the app during its daily update check no longer crashes it. When an update cannot be installed, you hear why.
- Settings left open no longer undo schedules or volumes that changed meanwhile.
- Your stations and settings are safer when their files cannot be read or are in use at start.

## 0.3.40

- Stations that open with an ad keep playing after it. On some, such as Shine 128 from Olivet, the sound stopped when the ad ended.

## 0.3.39

- Search puts the best match first again: the station with exactly the name you typed, then names that begin with it, then names that contain it, popular ones first. In 0.3.38 results came in the order the directories answered, so "slam" could give you Radio Islam before SLAM!.
- Search finds a station without its filler words: "slam fm" finds SLAM!.
- Tune receiver has more controls. KiwiSDR and OpenWebRX receivers have a filter width. OpenWebRX receivers also have squelch and, where the receiver offers them, decoders that turn Morse code, RTTY and PSK into text you can read. FM-DX receivers that allow it can be forced to mono, which changes the sound for everyone listening.
- FM-DX receivers stay where you tune them. BlindRadio did not show up as a listener, so a receiver with nobody else on it could go back to its owner's frequency after ten seconds, or turn off.
- On FM-DX, Tune receiver says how many others are listening before you change what they hear, and tells you when somebody else tunes the receiver. The frequency box follows. If a change did not take, you hear the frequency it is still on.
- FM-DX receivers use the range their owner allows. Before, BlindRadio offered 64 to 108 MHz on all of them. Receivers that are on long wave, medium wave or shortwave can be tuned there; before, one step moved them up to FM.
- FM steps in the Americas go from channel to channel, such as 98.5 to 98.7.
- FM-DX stations are named by their transmitter and its city when the receiver knows them, so weak signals no longer give garbled names.
- Where a receiver's owner does not let listeners tune, Tune receiver says the frequency, station and signal.
- Tune receiver has the frequency box right after the steps, before the mode and the filters.
- Radio Receivers in Browse says what each kind is for: FM Radio (FM-DX), Shortwave (KiwiSDR) and Many Bands (OpenWebRX). Receiver names no longer hold rows of flags and other pictures.
- While a receiver is still connecting or does not let you in, Tune receiver says so.
- Automatic steps on a KiwiSDR follow the channels its owner has set for each band.
- Favorites can stay the same on several devices, also with BlindRadio on a computer, through a folder that Syncthing or another app keeps in step. Choose the folder in Settings on each device. The files in it are plain text.
- Detect streams on a web page finds more. When a page shows no stream, BlindRadio looks for stations in Moondust with that home page. Global Player, RadioPlay and Radio.co pages are read directly. Listener counts are shown where the server gives them.
- Networks has Sveriges Radio, 36 stations at 320k, in a new Swedish folder.
- Settings has a new choice to play a sound when a search is done. It is off at first.

## 0.3.38

- Search shows results as each directory answers. You land on the first ones right away, and the rest are added below them. Before, nothing appeared until the slowest directory was done, which took up to 8 seconds. When all have answered, BlindRadio says how many results there are.
- Opening Search gets the big station lists ready while you type. A list that takes too long for one search is kept for the next.
- Search looks through all of Moondust, about 65,000 stations in every country. Before, it covered 12 countries and often ran out of time. BlindRadio keeps a copy, so this part also works when Moondust cannot be reached.
- Networks has 29 new networks, among them Radio France, Radio-Canada, Radio România, BFBS, Nation Radio, UrbanRadio.com, CBN Radio, RNE, RTHK, ERR and WWCR, and new language folders: Chinese, Estonian, French, Japanese, Romanian and Spanish.
- More stations in existing networks: classical, jazz and music stations in NPR, 16 in ABC Australia, 12 in SABC, 9 each in Rova and ARN Australia, Velvet and ParaSoul in Radio Paradise, Kool FM, SWU.FM and Rinse France in Rinse FM, and more in Party Vibe, 181.fm, KCRW, 1.FM, Moody Radio, Boom Radio and Minnesota Public Radio.
- Better sound: nearly all BBC stations, Radio Paradise and KEXP play at 320k, and KCRW, GBH and Maine Public at 256k. SomaFM, K-LOVE, Air1, RNZ, ARN Australia, WFMU and some Triple M stations are better too. These use more data. KEXP, WFUV and WBAI play again. A station you saved earlier keeps its old address; add it again from Networks to get the new one.
- Detect streams on a web page lists every stream a page or server has. Before, it stopped at 40, so a big server such as Global's showed only part of its nearly 300.

## 0.3.37

- Locus Sonus opens again in Browse, and its microphones are back in Search. The site changed its list.

## 0.3.36

- Radio Receivers is new in Browse and Search: over 1,500 radios that people share on the web. FM-DX has FM tuners by country, KiwiSDR has shortwave, medium wave and long wave, and OpenWebRX has many bands. They play, record and go into Favorites like any station.
- Tune receiver, in Menu and in the now-playing line's actions while a receiver plays, changes its frequency and mode. On KiwiSDR and OpenWebRX you can add the frequency to Favorites. An FM-DX receiver is one radio for everyone on it, so tuning it changes what all its listeners hear; BlindRadio never does that by itself.
- Menu, This list, Play random station plays any station from the list you are in.
- Search remembers your last 10 names: Menu, Recent searches.
- Station page links from Radio Garden now play, and ASX playlists can be imported.

## 0.3.32

- Playback speed changes by 0.01x per Faster or Slower, so you can set speeds such as 1.01x or 0.99x.

## 0.3.29

- Find replacement stream looks for a new address for a saved station and lets you preview and confirm the change.
- Detect streams on a web page verifies audio, lists Icecast and SHOUTcast server streams by name, and can refresh results while keeping your place.
- Open and import XSPF playlists.
- Browse live soundscapes from Locus Sonus. Radio Browser tries another mirror when its first mirror fails.

## 0.3.28

- Titles sent by stations wait for audio to start before they appear or are spoken.

## 0.3.23

- Detect streams on a web page finds the station on iHeartRadio pages: a station site such as kube933.iheart.com or a live page such as iheart.com/live/z100-1469/ gives that station's own stream, with its name, dial and city as Browse shows them. Before, z100.iheart.com and other sites that start their player from a script found nothing, and kube933.iheart.com gave the HLS address instead of the plain stream, which carries song titles and starts sooner.

## 0.3.21

- The SerrebiRadio list follows itself: at start and every six hours BlindRadio asks whether it changed, downloads it only when it has, and adds its new stations, saying how many. Nothing is removed, and a deleted SerrebiRadio list stays deleted.
- Polska (rstreams.ovh) keeps its copy between runs and downloads the file again only when it has changed. Without a connection, the kept copy still browses and searches.

## 0.3.20

- Playback speed for the time-shift buffer, 0.5x to 2x: Faster, Slower and Normal speed in Menu, Time-shift, and Faster and Slower on the now-playing line. Faster catches up on a program you went back in, then plays live at normal speed. Slower falls behind live. Voices keep their pitch; Settings, Speed keeps the pitch off switches to tape speed.
- Station sound has Hide song titles from this station, for a station whose title changes too often to be useful.
- Changing the volume while muted unmutes and says so.
- Browse folders have Add folder to list: the whole folder with its subfolders goes into a list or folder you pick.
- Update from directory, on a list or folder filed from a directory, reads it again: new stations arrive in the same subfolders and changed addresses are followed. Nothing is removed. This list, Update directory folders does every such folder at once.
- Add to list and Add folder to list pick the destination as a tree: a list first, then a folder inside it.
- Add station and Detect streams start with the address on the clipboard when it holds one whole web address.
- Networks in Browse is sorted by language: English, Polish and Russian. Radio Record is under Russian.
- New under Polish: Polska (rstreams.ovh), the licensed Polish stations on air, in their author's groups. Search finds them by name.
- Detect streams follows a site's Listen Live links and pop-up players, and reads Triton (player.listenlive.co) and SecureNet players, used by many North American stations.
- The version number matches BlindRadio for desktop.

## 0.3.16

- Menu, Report an issue on GitHub asks for a title and a description, then opens GitHub's new issue page with both filled in and your BlindRadio version and device added. Sign in on GitHub and press Create.

## 0.3.15

- Updated the native engine and stream playlist parser.
- Updated Android build tools to remove a Gradle deprecation.

## 0.3.14

- When YouTube requires sign-in, detection and playback explain that you can open the stream in your browser.

## 0.3.13

- A link copied from a web page or a chat that carries unseen characters in front of it, such as a BOM or a direction mark, plays again. The engine now strips those before the address.

## 0.3.12

- Fix decompression errors during YouTube live playback.
- Detect Football360 live audio through its player feed and report errors when the provider blocks access.
- Detect MPEG-TS links and direct video player sources that expose supported audio streams.

## 0.3.11

- Detect streams on a web page can find streams in same-site player frames that require a referrer, including Shabakeh 3 on Parsa TV.

## 0.3.10

- Detect streams on a web page finds relative stream paths in player scripts and honors the page's declared base URL.

## 0.3.9

- Browse Global under Networks for 142 live stations, including all feeds from the former Capital network.
- Radio Record uses verified 320 kbps MP3 feeds for all 117 catalog stations, including Future House, Trancemission, and Progressive. The Saint Petersburg, Moscow, and Moldova broadcasts are also listed by region.

## 0.3.8

- This list offers Flat playlist view and Grouped playlist view for each playlist. Flat view follows the file order. Refresh SerrebiRadio or reimport an older playlist into the same list to recover its file order.

## 0.3.7

- Detect streams on a web page finds scheme-relative stream links in player scripts. Relative links now resolve from the final page address after redirects.
- Stream detection reports an error if the search fails and times out after 90 seconds.

## 0.3.5

- Import folder of playlists: pick a folder of M3U or PLS files and it becomes a list, or a folder in Custom Stations. Each file becomes a folder named after it, and subfolders stay subfolders.
- Export as folder of playlists writes a list as a new folder holding one playlist file for each of its folders.
- Export as playlist file now keeps folders. Before, every station landed loose in one list.
- The version number matches BlindRadio for desktop.

## 0.3.4

- Last.fm scrobbling is gone: it needed an API key and secret of your own. Old Last.fm settings are dropped.
- Libre.fm scrobbling signs in with just your user name and password: Settings, Songs, Sign in to Libre.fm. It says whose account it signed in to and keeps only the sign-in, never the password. Clear the user name to sign out.
- ListenBrainz can scrobble to a server of your own, or to Maloja or Koito: type its address in ListenBrainz server. Blank is listenbrainz.org.
- Check ListenBrainz says whose token it is, or why the server refused it.
- A song whose title names no artist is no longer sent to be scrobbled. Both services refuse such listens.
- The version number matches BlindRadio for desktop.

## 0.3.3

- HLS stations that put commas in their song details, such as KCRW and iHeartRadio stations, no longer make BlindRadio request audio files that do not exist.
- A song title containing a comma is no longer cut off at the comma on HLS stations.
- HLS stations that send a segment number where the title goes no longer announce a new number every few seconds.
- Daily and weekly alarms and scheduled recordings keep their clock time when daylight saving changes. An 8:00 alarm used to move to 7:00 or 9:00.
- An HLS station whose encryption line is damaged is refused instead of playing noise.
- The version number now matches BlindRadio for desktop.

## 0.3.2

- Help, About now lists every project link as its own button (GitHub, Forgejo, Projects, Telegram, Full credits), so a keyboard or a screen reader reaches each one instead of URLs buried in text.

## 0.3.1

- Stations on older secure servers play, such as Radio Koszalin (https://stream6.nadaje.com:8503/). They said "Unreachable" while VLC played them: their servers only speak an old kind of encryption, and BlindRadio now falls back to one that speaks it.

## 0.3.0

- YouTube and Twitch live streams play: add a station by its link (a video, a channel's live page, a Twitch channel) and it plays the audio-only stream. No helper apps; a link that expires is looked up again on reconnect.
- Detect streams on a web page (Lists): paste a station's page, or a YouTube or Twitch link, and play or file what it finds.
- Folders copy, cut and paste whole, into another folder or list.
- Equalizer: save your own presets, apply and delete them.
- Settings: keep the time-shift buffer as the station sends it, for a much longer buffer in less memory.

## 0.2.0

- Settings: every desktop setting that applies on Android, including "Play a station as I move to it" to turn off tuning on TalkBack swipes, touch and arrow keys.
- Time-shift: pause holds the stream; back, forward, start of buffer, go live, previous and next song in the buffer.
- Recording: record, pause, songs as separate files, save the buffer or single songs; files go to Music/BlindRadio.
- Scheduled recordings and alarms, started by Android at their time even with BlindRadio closed.
- Sleep timer, volume (remembered per station), mute, equalizer with presets and ten bands, audio channels.
- Previous and Next Station, Go to the playing station.
- Your lists with their folders: new lists and folders, rename, move, delete, copy, cut and paste, add to any list, edit stations.
- Recent list; Song history; Open homepage; Copy stream address; per-station sound settings.
- Search filters (genre, country, language, sort) and sorting in Browse; Filter this list; letter keys jump.
- Import and export playlist files.
- The now-playing line shows play time, format, buffer position, recording and sleep timer; its TalkBack actions are the player.
- Plays are reported to Radio Browser, as its rules ask.
- Check for Updates, daily or from Menu, installs new releases.
- Help, What's new and About in Menu.
- Fixed: on 32-bit Android 10 TVs the app could close by itself; Android blocked a system call the engine tried first.

## 0.1.0

- First release: BlindRadio for Android phones, tablets and Android TV, Android 10 to 17.
- Landing on a station tunes it: TalkBack swipes and touch, or the D-pad on TV.
- Station actions in TalkBack's actions menu and on long press: Favorites, Station details, Delete.
- Lists, Search and Browse, from the desktop BlindRadio engine.
- Plays on with the screen off; notification, headset and remote keys stop and start it.
