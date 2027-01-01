package dev.serrebi.blindradio

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.app.DatePickerDialog
import android.app.TimePickerDialog
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioManager
import android.media.MediaScannerConnection
import android.media.ToneGenerator
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.SystemClock
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.OpenableColumns
import android.provider.Settings
import android.text.InputType
import android.text.SpannableStringBuilder
import android.text.style.RelativeSizeSpan
import android.view.ContextMenu
import android.view.KeyEvent
import android.view.MenuItem
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import android.view.inputmethod.EditorInfo
import android.widget.AdapterView
import android.widget.BaseAdapter
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.SeekBar
import android.widget.TextView
import android.window.OnBackInvokedDispatcher
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.text.DateFormat
import java.util.Calendar
import java.util.Date

/** A list row: a station, a folder, the row that loads the next page, or a plain item. */
sealed class Row {
    /** [index] = its place in a library level, for moving and deleting (-1 elsewhere). */
    class Station(val s: JSONObject, val index: Int = -1, val place: JSONObject? = null) : Row()
    /** A directory folder in Browse. */
    class Folder(val id: String, val name: String) : Row()
    /** A folder of one of your lists, or (in All Lists) a whole list. */
    class Lib(val place: JSONObject, val name: String, val count: Int, val isList: Boolean) : Row()
    class More(val id: String) : Row()
    class Item(val text: String, val id: String) : Row()
}

enum class Kind { MAIN, LEVEL, BROWSE, SEARCH, FILTER, DETECT, SCHEDULES }

sealed interface StreamScan {
    data class Page(val address: String) : StreamScan
    data class Replacement(val original: JSONObject) : StreamScan
}

/** One level of the screen stack. */
class Screen(val kind: Kind, var title: String, val id: String? = null, val place: JSONObject? = null, val scan: StreamScan? = null) {
    var rows: MutableList<Row> = mutableListOf()
    var pos = 0
    /** A filtered list: fresh rows after a change. */
    var refill: (() -> List<Row>)? = null
    /** Browse or Detect: still waiting for results. */
    var loading = false
    /** Search and Browse: the chosen sort (-1 = the directory's own). */
    var sort = -1
    var reverse = false
    var genre: String? = null
    var country: String? = null
    var language: String? = null
    var seq = 0
    /** Search: every result, best match first; whether some are not on screen yet; when rows were last added. */
    val found = mutableListOf<Row>()
    var more = false
    var grownAt = 0L
}

/**
 * One screen, one list. Landing on a station tunes it, like turning a dial:
 * TalkBack focus (a swipe or a touch), or the D-pad on TV (Settings can turn that off).
 * Everything a station offers is a TalkBack action (or a long press), not a button;
 * the player's commands are actions on the now-playing line and in Menu.
 */
class MainActivity : Activity() {
    private companion object {
        const val QUIET_MS = 600L
        /** Search: new rows go on screen this far apart, because each time can make TalkBack read its row again. */
        const val GROW_MS = 2000L
        /** How often the favorites sync looks whether it is due. */
        const val SYNC_TICK_MS = 3000L
        const val RECEIVER_SETTLES_MS = 2500L
        const val IMPORT = 1
        const val EXPORT = 2
        const val IMPORT_FOLDER = 3
        const val EXPORT_FOLDER = 4
        val PLAYLIST_EXT = setOf("m3u", "m3u8", "m3u_plus", "pls", "xspf", "asx")
        var scanSeq = 0
    }

    private val stack = ArrayList<Screen>()
    private lateinit var heading: TextView
    private lateinit var now: TextView
    private lateinit var message: TextView
    private lateinit var query: EditText
    private lateinit var list: ListView
    private val adapter = RowAdapter()

    /** Row index to dial index (stations only), -1 for everything else. */
    private var dial = IntArray(0)
    /** The row the screen opened on: landing there does not tune, a move away and back does. */
    private var quietRow = -1
    /** ListView reports its own first selection as the screen opens (D-pad mode): not the user. */
    private var quietUntil = 0L
    private var lastTuned = -1
    private var mainListId = ""
    private var shownPlaying: Pair<String, String>? = null
    /** Copy or Cut: the station, and for a cut, where it is taken from. */
    private var clip: Pair<JSONObject, JSONObject?>? = null
    /** Copy Folder or Cut Folder: where the folder is, and whether it moves. */
    private var folderClip: Pair<JSONObject, Boolean>? = null
    private var filters: JSONObject? = null
    private var whenFilters: (() -> Unit)? = null
    private var exportText = ""
    /** Export as folder: the list's name and its files, waiting for the picked folder. */
    private var exportFiles: JSONObject? = null
    private var details: Pair<String, AlertDialog>? = null
    /** What an open form waits for from the engine, by event: a station's name, a seek, a frequency list. */
    private val waiting = HashMap<String, (JSONObject) -> Unit>()
    private var askSeq = 0

    private val cur get() = stack.last()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        volumeControlStream = AudioManager.STREAM_MUSIC
        buildViews()
        val err = Engine.start(this)
        if (err != null) {
            say(getString(R.string.no_engine, err))
            return
        }
        Engine.listener = ::onEvent
        val start = Engine.call("android", JSONObject().put("record_dir", recordDir())) as JSONObject
        Engine.reloadSettings()
        stack.add(Screen(Kind.MAIN, getString(R.string.stations)))
        loadMain()
        askNotifications()
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT) { back() }
        }
        if (start.optBoolean("play_last") && start.optBoolean("first") && Engine.playing == null) Engine.toggle()
        Alarms.sync(this)
        Updater.daily(this, ::say)
    }

    private val sync by lazy { FavoritesSync(applicationContext, ::synced) { say(getString(R.string.sync_failed, it)) } }

    private fun syncTick() {
        if (!Engine.visible || Engine.listener != ::onEvent) return
        // Not under an open window: it may be about a favorite that is about to move.
        if (hasWindowFocus()) sync.tick(SystemClock.uptimeMillis())
        list.postDelayed(syncTicker, SYNC_TICK_MS)
    }

    private val syncTicker = Runnable(::syncTick)

    /** Another device changed the favorites. */
    private fun synced() {
        if (!isDestroyed && (cur.kind == Kind.MAIN || cur.kind == Kind.LEVEL)) reload()
    }

    override fun onStart() {
        super.onStart()
        Engine.visible = true
        if (Engine.started) {
            Engine.listener = ::onEvent
            refreshState()
            list.removeCallbacks(syncTicker)
            list.postDelayed(syncTicker, SYNC_TICK_MS)
        }
    }

    private var resumedOnce = false

    override fun onResume() {
        super.onResume()
        // Back from Settings: the dial and folder choices may have changed.
        if (resumedOnce && Engine.started) {
            // A recordings folder left blank there means the usual one again.
            Engine.call("android", JSONObject().put("record_dir", recordDir()))
            Engine.reloadSettings()
            if (stack.size == 1) loadMain(keep = true)
        }
        resumedOnce = true
    }

    override fun onStop() {
        Engine.visible = false
        super.onStop()
    }

    override fun onDestroy() {
        if (Engine.listener == ::onEvent) {
            stack.lastOrNull { it.scan != null && it.loading }?.let(::cancelScan)
            Engine.listener = null
        }
        super.onDestroy()
    }

    // Android 12 and older; 13 and later use the OnBackInvokedCallback set in onCreate.
    @SuppressLint("GestureBackNavigation")
    @Deprecated("Android 12 and older")
    override fun onBackPressed() = back()

    private fun back() {
        if (stack.size > 1) {
            cancelScan(stack.removeAt(stack.size - 1))
            reload()
        } else {
            finish()
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (!Engine.started) return super.onKeyDown(keyCode, event)
        when (keyCode) {
            KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, KeyEvent.KEYCODE_HEADSETHOOK -> Engine.toggle()
            KeyEvent.KEYCODE_MEDIA_PLAY -> Engine.play()
            KeyEvent.KEYCODE_MEDIA_PAUSE -> Engine.pause()
            KeyEvent.KEYCODE_MEDIA_STOP -> Engine.stop()
            KeyEvent.KEYCODE_MEDIA_REWIND -> Engine.run("seek", -1)
            KeyEvent.KEYCODE_MEDIA_FAST_FORWARD -> Engine.run("seek", 1)
            KeyEvent.KEYCODE_MEDIA_PREVIOUS -> Engine.run("prev_station")
            KeyEvent.KEYCODE_MEDIA_NEXT -> Engine.run("next_station")
            KeyEvent.KEYCODE_MEDIA_RECORD -> Engine.run("record")
            // TV remotes: channel keys turn the dial without moving off the list.
            KeyEvent.KEYCODE_CHANNEL_UP -> step(-1)
            KeyEvent.KEYCODE_CHANNEL_DOWN -> step(1)
            KeyEvent.KEYCODE_MENU -> menu()
            else -> {
                val c = event.unicodeChar.toChar()
                if (list.hasFocus() && c.isLetterOrDigit()) { jump(c); return true }
                return super.onKeyDown(keyCode, event)
            }
        }
        return true
    }

    /** Typing a letter in the list: the next row starting with it, as desktop lists do. */
    private fun jump(c: Char) {
        val rows = cur.rows
        if (rows.isEmpty()) return
        val from = list.selectedItemPosition.coerceAtLeast(cur.pos)
        for (k in 1..rows.size) {
            val i = (from + k) % rows.size
            if (label(rows[i]).startsWith(c, ignoreCase = true)) { goTo(i); return }
        }
    }

    private fun step(d: Int) {
        val i = (list.selectedItemPosition.takeIf { it >= 0 } ?: cur.pos) + d
        if (i in cur.rows.indices) goTo(i)
    }

    private fun goTo(i: Int) {
        quietUntil = 0
        list.setSelection(i)
        landed(i)
        list.post { list.getChildAt(i - list.firstVisiblePosition)?.let(::accessibilityFocus) }
    }

    @SuppressLint("AccessibilityFocus")
    private fun accessibilityFocus(v: View) {
        v.performAccessibilityAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
    }

    private fun askNotifications() {
        if (Build.VERSION.SDK_INT < 33) return
        if (packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)) return
        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
    }

    /** Music/BlindRadio, where file apps look (Android 11+); else the app's own music folder. */
    private fun recordDir(): String {
        if (Build.VERSION.SDK_INT >= 30) {
            @Suppress("DEPRECATION")
            val d = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_MUSIC), "BlindRadio")
            if ((d.isDirectory || d.mkdirs()) && d.canWrite()) return d.path
        }
        return (getExternalFilesDir(Environment.DIRECTORY_MUSIC) ?: filesDir).path
    }

    // ---- views ----

    private fun buildViews() {
        val pad = dp(12)
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }
        // Android 15+ draws under the bars: keep everything inside them.
        root.setOnApplyWindowInsetsListener { v, insets ->
            val bars = if (Build.VERSION.SDK_INT >= 30) {
                insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime())
            } else {
                @Suppress("DEPRECATION") insets.systemWindowInsets
            }
            v.setPadding(pad + bars.left, pad + bars.top, pad + bars.right, pad + bars.bottom)
            insets
        }
        heading = TextView(this).apply {
            textSize = 22f
            isAccessibilityHeading = true
        }
        now = NowView(this).apply {
            textSize = 16f
            isFocusable = true
            minHeight = dp(48)
            setOnClickListener { if (Engine.started) Engine.toggle() }
            setOnLongClickListener { if (Engine.started) player(); true }
        }
        message = TextView(this).apply {
            textSize = 16f
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }
        val buttons = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        fun button(text: Int, onClick: () -> Unit) = Button(this).apply {
            setText(text)
            setOnClickListener { if (Engine.started) onClick() }
            buttons.addView(this, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
        button(R.string.lists) { chooseList() }
        button(R.string.search) { openSearch() }
        button(R.string.browse) { openBrowse(null, getString(R.string.browse)) }
        button(R.string.menu) { menu() }
        query = EditText(this).apply {
            hint = getString(R.string.search_hint)
            inputType = InputType.TYPE_CLASS_TEXT
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            isSingleLine = true
            visibility = View.GONE
            setOnEditorActionListener { _, action, event ->
                val enter = event?.keyCode == KeyEvent.KEYCODE_ENTER && event.action == KeyEvent.ACTION_DOWN
                if (action == EditorInfo.IME_ACTION_SEARCH || enter) { search(); true } else false
            }
        }
        list = ListView(this).apply {
            adapter = this@MainActivity.adapter
            itemsCanFocus = false
            onItemClickListener = AdapterView.OnItemClickListener { _, _, pos, _ -> activate(pos) }
            onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                // The D-pad moving the selection (TV, keyboards).
                override fun onItemSelected(p: AdapterView<*>?, v: View?, pos: Int, id: Long) = landed(pos)
                override fun onNothingSelected(p: AdapterView<*>?) {}
            }
        }
        registerForContextMenu(list)
        val wrap = ViewGroup.LayoutParams.WRAP_CONTENT
        val full = ViewGroup.LayoutParams.MATCH_PARENT
        root.addView(heading, LinearLayout.LayoutParams(full, wrap))
        root.addView(now, LinearLayout.LayoutParams(full, wrap))
        root.addView(message, LinearLayout.LayoutParams(full, wrap))
        root.addView(buttons, LinearLayout.LayoutParams(full, wrap))
        root.addView(query, LinearLayout.LayoutParams(full, wrap))
        root.addView(list, LinearLayout.LayoutParams(full, 0, 1f))
        setContentView(root)
    }

    private fun say(text: String) {
        message.speak(text)
    }

    /** A confirmation of something the user did: Settings' Announce Actions governs it. */
    private fun act(text: String) {
        if (Engine.flag("announce_actions")) say(text)
    }

    private fun refreshState() {
        now.text = Engine.line.ifEmpty { getString(R.string.stopped) }
        val playing = Engine.playing?.let { it.optString("id") to it.optString("url") }
        if (playing != shownPlaying) {
            shownPlaying = playing
            // Rebind the visible rows in place: a full refresh would move TalkBack.
            for (i in 0 until list.childCount) {
                val pos = list.firstVisiblePosition + i
                if (pos < adapter.count) adapter.getView(pos, list.getChildAt(i), list)
            }
        }
    }

    // ---- screens ----

    private fun stationsOf(arr: JSONArray?) = arr?.objects()?.map { Row.Station(it) as Row }?.toMutableList() ?: mutableListOf()

    private fun levelRows(place: JSONObject): Pair<String, MutableList<Row>> {
        val l = Engine.call("level", place) as JSONObject
        return l.getString("title") to l.getJSONArray("rows").objects().map(::libraryRow).toMutableList()
    }

    private fun libraryRow(r: JSONObject) = when (r.getString("t")) {
        "lib" -> Row.Lib(r.getJSONObject("place"), r.getString("name"), r.optInt("count"), r.optBoolean("list"))
        else -> Row.Station(r.getJSONObject("s"), r.optInt("i", -1), r.optJSONObject("place"))
    }

    /** The stations of a list or folder and of every folder in it, each with its place. */
    private fun stationsUnder(place: JSONObject) = (Engine.call("stations_under", place) as JSONArray).objects().map(::libraryRow)

    private fun place(list: String, path: JSONArray = JSONArray()) = JSONObject().put("list", list).put("path", path)

    /** The main list: flat like the desktop dial, or as its folders (Settings). */
    private fun loadMain(keep: Boolean = false) {
        val m = Engine.call("main") as JSONObject
        mainListId = m.getString("id")
        val old = stack.first()
        val root = if (m.optBoolean("flat", true)) {
            Screen(Kind.MAIN, m.getString("name")).also { it.rows = stationsOf(m.optJSONArray("stations")) }
        } else {
            val p = place(mainListId)
            val (title, rows) = levelRows(p)
            Screen(Kind.LEVEL, title, place = p).also { it.rows = rows }
        }
        val current = m.optString("current")
        root.pos = if (keep && old.kind == root.kind) old.pos.coerceAtMost(maxOf(root.rows.size - 1, 0))
        else root.rows.indexOfFirst { it is Row.Station && it.s.optString("id") == current }.coerceAtLeast(0)
        stack[0] = root
        // Only before the first list has arrived: one of your own can be empty.
        if (root.rows.isEmpty() && Engine.settings.isNull("main_list") && m.optJSONArray("stations")?.length() == 0) say(getString(R.string.starter_loading))
        if (stack.size == 1) show()
    }

    /** Fresh rows for the screen on top after a change to the library; the place stays. */
    private fun reload() {
        val s = cur
        when (s.kind) {
            Kind.MAIN -> { loadMain(keep = true); return }
            Kind.LEVEL -> try {
                val (title, rows) = levelRows(s.place!!)
                s.title = title
                s.rows = rows
                s.pos = s.pos.coerceAtMost(maxOf(rows.size - 1, 0))
            } catch (e: EngineError) {
                // The folder went away (deleted from inside it): one level up.
                if (stack.size > 1) { stack.removeAt(stack.size - 1); reload(); return }
            }
            Kind.SCHEDULES -> s.rows = scheduleRows()
            Kind.FILTER -> s.refill?.let { s.rows = it().toMutableList() }
            else -> {}
        }
        show()
    }

    /** Puts the top screen on the list, the dial on its stations, and focus on its row. */
    private fun show() {
        val s = cur
        heading.text = s.title
        query.visibility = if (s.kind == Kind.SEARCH) View.VISIBLE else View.GONE
        rowsChanged()
        refreshState()
        if (s.rows.isEmpty()) {
            if (s.kind == Kind.SEARCH) query.requestFocus() else list.requestFocus()
            return
        }
        val pos = s.pos.coerceIn(0, s.rows.size - 1)
        quietRow = pos
        quietUntil = SystemClock.uptimeMillis() + QUIET_MS
        lastTuned = -1
        list.setSelection(pos)
        list.requestFocus()
        // TalkBack lands on the remembered row too (back from a folder lands on that folder,
        // not the top of the screen); quietRow keeps that from tuning.
        list.post { if (cur === s) list.getChildAt(pos - list.firstVisiblePosition)?.let(::accessibilityFocus) }
    }

    /** The dial and the list follow the rows of the top screen. */
    private fun rowsChanged() {
        val stations = JSONArray()
        dial = IntArray(cur.rows.size) { i ->
            val r = cur.rows[i]
            if (r is Row.Station) { stations.put(r.s); stations.length() - 1 } else -1
        }
        Engine.call("dial", stations)
        adapter.notifyDataSetChanged()
    }

    private fun push(screen: Screen) {
        stack.add(screen)
        show()
    }

    private fun popToRoot() {
        while (stack.size > 1) cancelScan(stack.removeAt(stack.size - 1))
    }

    private fun openSearch() {
        if (cur.kind == Kind.SEARCH) { query.requestFocus(); return }
        Engine.call("warm")
        push(Screen(Kind.SEARCH, getString(R.string.search)))
        query.requestFocus()
    }

    private fun search() {
        val s = stack.lastOrNull { it.kind == Kind.SEARCH } ?: return
        val text = query.text.toString().trim()
        if (text.isEmpty() && s.genre == null && s.country == null && s.language == null) return
        say(getString(R.string.searching))
        query.setText(text)
        s.seq++
        s.rows.clear()
        s.found.clear()
        s.more = false
        if (s === cur) rowsChanged()
        Engine.call(
            "search",
            JSONObject().put("name", text).put("genre", s.genre ?: JSONObject.NULL).put("country", s.country ?: JSONObject.NULL)
                .put("language", s.language ?: JSONObject.NULL).put("sort", s.sort).put("reverse", s.reverse).put("seq", s.seq),
        )
        // The engine just added it to the recent searches.
        Engine.reloadSettings()
        Engine.schedule()
    }

    private fun recentNames() = Engine.settings.optJSONArray("recent_searches")?.strings().orEmpty()

    private fun recentSearches() {
        val names = recentNames()
        choose(getString(R.string.recent_searches), names + getString(R.string.clear_searches)) { i ->
            if (i < names.size) {
                query.setText(names[i])
                search()
            } else {
                Engine.call("clear_searches")
                Engine.reloadSettings()
                act(getString(R.string.searches_cleared))
            }
        }
    }

    private fun openBrowse(id: String?, name: String, sort: Int = -1, reverse: Boolean = false) {
        val screen = Screen(Kind.BROWSE, name, id)
        screen.sort = sort
        screen.reverse = reverse
        if (id == null) {
            screen.rows = nodes(Engine.call("browse") as JSONArray)
        } else {
            screen.loading = true
            say(getString(R.string.loading))
            Engine.call("browse", JSONObject().put("id", id).put("sort", sort).put("reverse", reverse))
            Engine.schedule()
        }
        push(screen)
    }

    private fun nodes(arr: JSONArray) = arr.objects().map { n ->
        when (n.getString("t")) {
            "folder" -> Row.Folder(n.getString("id"), n.getString("name"))
            "more" -> Row.More(n.getString("id"))
            else -> Row.Station(n.getJSONObject("s"))
        }
    }.toMutableList()

    private fun openLevel(place: JSONObject) {
        val (title, rows) = levelRows(place)
        push(Screen(Kind.LEVEL, title, place = place).also { it.rows = rows })
    }

    private fun chooseList() {
        val lists = (Engine.call("lists") as JSONArray).objects()
        val names = lists.map { it.getString("name") } + listOf(
            getString(R.string.new_list), getString(R.string.add_station), getString(R.string.open_address), getString(R.string.detect), getString(R.string.import_playlist), getString(R.string.import_folder), getString(R.string.get_starter),
        )
        choose(getString(R.string.lists), names) { which ->
            when (which - lists.size) {
                0 -> newList()
                1 -> addStation()
                2 -> openAddress()
                3 -> detect()
                4 -> importPlaylist()
                5 -> importFolder()
                6 -> { say(getString(R.string.starter_loading)); Engine.call("starter"); Engine.schedule() }
                else -> setMain(lists[which].getString("id"))
            }
        }
    }

    private fun setMain(id: String) {
        Engine.call("set_main", id)
        Engine.reloadSettings()
        popToRoot()
        loadMain()
    }

    private fun newList() = askText(getString(R.string.new_list), getString(R.string.name)) { name ->
        if (name.isEmpty()) return@askText
        val id = Engine.call("list_new", name) as String
        act(getString(R.string.list_made, name))
        setMain(id)
    }

    private fun addStation() {
        val f = Form(this)
        val name = f.text(getString(R.string.name), "")
        val url = f.text(getString(R.string.address), clipUrl(), InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI)
        nameButton(f, name, url)
        // None picked: Custom Stations.
        var place: JSONObject? = null
        f.button(getString(R.string.add_where, getString(R.string.custom_stations))) { b ->
            pickDestination(getString(R.string.add_station)) { p, n -> place = p; b.text = getString(R.string.add_where, n) }
        }
        askForm(getString(R.string.add_station), f, R.string.add) {
            val st = Engine.call("add_custom", JSONObject().put("name", name.text).put("url", url.text).put("place", place ?: JSONObject.NULL)) as JSONObject
            Engine.run("play", st)
            reload()
        }
    }

    /** Fills the name field with what the station at the address calls itself. */
    private fun nameButton(f: Form, name: EditText, url: EditText) {
        lateinit var said: TextView
        f.button(getString(R.string.name_from_station)) {
            val seq = ++askSeq
            try {
                Engine.call("station_name", JSONObject().put("url", url.text).put("seq", seq))
                said.speak(getString(R.string.name_looking))
                waiting["name"] = { e ->
                    if (e.optInt("seq") == seq) {
                        val got = if (e.isNull("name")) "" else e.getString("name")
                        if (got.isNotEmpty()) name.setText(got)
                        said.speak(got.ifEmpty { getString(R.string.name_not_found) })
                    }
                }
                Engine.schedule()
            } catch (e: EngineError) {
                said.speak(e.message ?: "")
            }
        }
        said = f.said("")
    }

    /** Plays an address without saving it; Recent still lists it. */
    private fun openAddress() {
        val f = Form(this)
        val url = f.text(getString(R.string.address), clipUrl(), InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI)
        askForm(getString(R.string.open_address), f, R.string.play) { Engine.run("open_url", url.text.toString()) }
    }

    /** The clipboard when it holds one whole web address, for an address field to start with. */
    private fun clipUrl(): String {
        val text = getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 }
            ?.getItemAt(0)?.coerceToText(this)?.toString()?.trim().orEmpty()
        return if (Regex("^(https?|sdr)://\\S+$", RegexOption.IGNORE_CASE).matches(text)) text else ""
    }

    /** Detect Audio Stream on Page: a web page, or a YouTube or Twitch link, to its streams. */
    private fun detect() = askText(getString(R.string.detect), getString(R.string.page_address), clipUrl(), InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI) { url ->
        if (url.isEmpty()) return@askText
        val screen = Screen(Kind.DETECT, getString(R.string.streams_found), scan = StreamScan.Page(url))
        push(screen)
        scan(screen)
    }

    private fun findReplacement(station: JSONObject) {
        val screen = Screen(Kind.DETECT, getString(R.string.replacement_streams, station.optString("name")), scan = StreamScan.Replacement(station))
        push(screen)
        scan(screen)
    }

    private fun scan(screen: Screen) {
        val scan = screen.scan ?: return
        stack.lastOrNull { it.scan != null && it.loading }?.let(::cancelScan)
        screen.seq = ++scanSeq
        val request = JSONObject().put("seq", screen.seq)
        when (scan) {
            is StreamScan.Page -> request.put("page", scan.address)
            is StreamScan.Replacement -> request.put("station", scan.original)
        }
        Engine.call("detect", request)
        screen.loading = true
        say(getString(R.string.loading))
        Engine.schedule()
    }

    private fun cancelScan(screen: Screen) {
        if (screen.scan == null || !screen.loading) return
        Engine.call("cancel_detection")
        screen.loading = false
    }

    private fun onEvent(e: JSONObject) {
        when (e.getString("k")) {
            "say", "title", "warn" -> say(e.getString("text"))
            // The sleep timer.
            "close" -> finishAndRemoveTask()
            "chat" -> waiting["chat"]?.invoke(e) ?: say(e.getString("text"))
            "name", "seek", "frequencies" -> waiting[e.getString("k")]?.invoke(e)
            "browse_export" -> if (Engine.visible) exportAs(e.getString("text"), e.getString("name"))
            "changed" -> { say(e.getString("text")); reload() }
            "saved" -> {
                say(e.getString("text"))
                val paths = e.optJSONArray("paths")?.strings().orEmpty()
                if (paths.isNotEmpty()) MediaScannerConnection.scanFile(this, paths.toTypedArray(), null, null)
            }
            "state" -> refreshState()
            "lists" -> {
                loadMain(keep = true)
                val root = stack.first()
                if (root.rows.isNotEmpty()) say("${root.title}, ${count(root.rows.size)}")
            }
            "history" -> {
                val items = e.getJSONArray("items").objects()
                if (items.isEmpty()) say(getString(R.string.no_history))
                else choose("${e.getString("heading")}: ${e.getString("name")}", items.map { it.getString("row") }) { copyText(items[it].getString("title")) }
            }
            "details" -> details?.let { (id, d) ->
                if (id == e.getString("id") && d.isShowing) d.setMessage(Engine.call("details_text", e.getJSONObject("station")) as String)
            }
            "filters" -> { filters = e; whenFilters?.invoke(); whenFilters = null }
            "detected" -> {
                val s = stack.lastOrNull { it.scan != null && it.loading && it.seq == e.optInt("seq") } ?: return
                s.loading = false
                chime()
                val error = e.optString("error")
                if (error.isNotEmpty()) {
                    if (s === cur) say(error)
                    return
                }
                val selected = (s.rows.getOrNull(s.pos) as? Row.Station)?.s?.optString("url")
                val rows = stationsOf(e.optJSONArray("stations"))
                if (rows.isEmpty()) {
                    val empty = if (s.scan is StreamScan.Replacement) R.string.no_replacements else R.string.no_streams
                    if (s === cur) say(getString(empty))
                    return
                }
                val position = rows.indexOfFirst { (it as? Row.Station)?.s?.optString("url") == selected }
                s.rows = rows
                s.pos = if (position >= 0) position else s.pos.coerceAtMost(rows.lastIndex)
                if (s === cur) {
                    show()
                    say(count(rows.size))
                }
            }
            "search" -> {
                val s = stack.lastOrNull { it.kind == Kind.SEARCH } ?: return
                if (e.optInt("seq") != s.seq) return
                val done = e.optBoolean("done")
                val at = e.optJSONArray("at")
                stationsOf(e.optJSONArray("stations")).forEachIndexed { i, row -> s.found.add(at!!.getInt(i), row) }
                if (at != null && at.length() > 0) s.more = true
                // The first results at once. Later ones go in below the row you are on, best match
                // first: a row added above it would move TalkBack.
                val first = s.rows.isEmpty()
                val now = SystemClock.uptimeMillis()
                if (s.more && (first || done || now - s.grownAt > GROW_MS)) {
                    val kept = s.rows.take(if (first) 0 else s.pos + 1)
                    val above = java.util.Collections.newSetFromMap(java.util.IdentityHashMap<Row, Boolean>()).apply { addAll(kept) }
                    s.rows = (kept + s.found.filter { it !in above }).toMutableList()
                    s.more = false
                    s.grownAt = now
                    if (first) s.pos = 0
                    if (s === cur) if (first) show() else rowsChanged()
                }
                if (done) chime()
                if (done) say(if (s.rows.isEmpty()) getString(R.string.empty) else count(s.rows.size))
            }
            "browse" -> {
                val id = e.getString("id")
                val err = e.optString("error")
                val got = e.optJSONArray("nodes")?.let(::nodes) ?: mutableListOf()
                // A Load More row asked for this id: the new page replaces that row.
                val more = stack.firstNotNullOfOrNull { s ->
                    s.rows.indexOfFirst { it is Row.More && it.id == id }.takeIf { it >= 0 }?.let { s to it }
                }
                if (more != null) {
                    // The row stays, to try again.
                    if (err.isNotEmpty()) return say(err)
                    val (s, i) = more
                    s.rows.removeAt(i)
                    s.rows.addAll(i, got)
                    s.pos = i
                    if (s === cur) show()
                    return
                }
                val s = stack.lastOrNull { it.kind == Kind.BROWSE && it.id == id && it.loading } ?: return
                s.loading = false
                s.rows = got
                s.pos = 0
                if (err.isNotEmpty()) say(err) else if (got.isEmpty()) say(getString(R.string.empty)) else say(s.title)
                if (s === cur) show()
            }
        }
    }

    private fun count(n: Int) = resources.getQuantityString(R.plurals.results, n, n)

    // ---- rows ----

    private fun label(r: Row) = when (r) {
        is Row.Station -> r.s.optString("name")
        is Row.Folder -> r.name
        is Row.Lib -> r.name
        is Row.More -> getString(R.string.load_more)
        is Row.Item -> r.text
    }

    private fun station(pos: Int) = (cur.rows.getOrNull(pos) as? Row.Station)?.s

    private fun isPlaying(s: JSONObject?) = s != null && Engine.playing?.let {
        it.optString("id") == s.optString("id") && it.optString("url") == s.optString("url")
    } == true

    /** Focus landed on a row: a station tunes in, unless it is where the screen opened. */
    private fun landed(pos: Int) {
        if (pos !in cur.rows.indices) return
        if (pos == quietRow || SystemClock.uptimeMillis() < quietUntil) return
        quietRow = -1
        cur.pos = pos
        val d = dial[pos]
        if (d < 0 || pos == lastTuned) return
        lastTuned = pos
        if (cur.scan is StreamScan.Replacement) return
        // Settings, Play a Station as I Move to It: off, a move only selects.
        if (!Engine.flag("play_on_move")) return
        if (isPlaying(station(pos))) return
        Engine.run("focus", d)
    }

    private fun activate(pos: Int) = attempt {
        cur.pos = pos
        when (val r = cur.rows.getOrNull(pos)) {
            is Row.Station -> {
                lastTuned = pos
                quietRow = -1
                if (isPlaying(r.s)) {
                    Engine.toggle()
                } else {
                    Engine.run("play", r.s)
                    // Settings, Close Lists When Playing: back to the main list.
                    val closeList = cur.kind in setOf(Kind.BROWSE, Kind.SEARCH, Kind.FILTER) || cur.scan is StreamScan.Page
                    if (Engine.flag("close_lists_when_playing") && closeList) {
                        popToRoot()
                        show()
                    }
                }
            }
            is Row.Folder -> openBrowse(r.id, r.name)
            is Row.Lib -> openLevel(r.place)
            is Row.More -> { say(getString(R.string.loading)); Engine.call("browse", JSONObject().put("id", r.id).put("sort", cur.sort).put("reverse", cur.reverse)); Engine.schedule() }
            is Row.Item -> actions(pos).firstOrNull()?.second?.invoke()
            null -> {}
        }
    }

    /** Where the rows sit in a list of yours, if they do (moves, deletes, cuts, pastes). */
    private fun rowPlace(): JSONObject? {
        val p = cur.place ?: return null
        return p.takeIf { cur.kind == Kind.LEVEL && it.getString("list") != "all-playlists" }
    }

    /** A row's actions, for TalkBack's actions menu and the long-press menu alike. */
    private fun actions(pos: Int): List<Pair<String, () -> Unit>> = when (val r = cur.rows.getOrNull(pos)) {
        is Row.Station -> stationActions(pos, r)
        is Row.Lib -> libActions(r)
        is Row.Item -> scheduleActions(r)
        is Row.Folder -> listOf(getString(R.string.open) to { openBrowse(r.id, r.name) }, getString(R.string.add_folder_to_list) to { addFolderToList(r) },
            getString(R.string.export_list) to {
                say(getString(R.string.loading))
                Engine.call("browse_export", JSONObject().put("id", r.id).put("name", r.name).put("sort", cur.sort).put("reverse", cur.reverse))
                Engine.schedule()
            },
            getString(R.string.move_up) to { browseMove(pos, true) }, getString(R.string.move_down) to { browseMove(pos, false) })
        else -> emptyList()
    }

    private fun copyText(text: String, tell: (String) -> Unit = ::act) {
        getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(getString(R.string.app_name), text))
        tell(getString(R.string.copied))
    }

    private fun stationActions(pos: Int, r: Row.Station): List<Pair<String, () -> Unit>> {
        val s = r.s
        val copyAddress = getString(R.string.copy_address) to { copyText(s.optString("url")) }
        val repair = cur.scan as? StreamScan.Replacement
        if (repair != null) return listOf(
            getString(R.string.use_stream) to { replaceStream(repair.original, s) },
            getString(R.string.details) to { showDetails(s) },
            copyAddress,
        )
        val out = ArrayList<Pair<String, () -> Unit>>()
        val fav = Engine.call("is_fav", s) == true
        out += getString(if (fav) R.string.remove_favorite else R.string.add_favorite) to {
            val nowFav = Engine.call("fav", s) == true
            act(getString(if (nowFav) R.string.added_favorite else R.string.removed_favorite))
            reload()
        }
        out += getString(R.string.add_to_list) to { addToList(s) }
        out += getString(R.string.details) to { showDetails(s) }
        out += getString(R.string.history) to { Engine.call("history", s); Engine.schedule() }
        val home = s.optJSONObject("details")?.optString("homepage").orEmpty()
        if (Regex("^https?://.*", RegexOption.IGNORE_CASE).matches(home)) out += getString(R.string.open_homepage) to { openUrl(home) }
        out += copyAddress
        if (Engine.call("in_library", s) == true) {
            out += getString(R.string.edit_station) to { editStation(s) }
            out += getString(R.string.find_replacement) to { findReplacement(s) }
        }
        out += getString(R.string.station_sound) to { stationSound(s) }
        out += getString(R.string.schedule) to { scheduleFor(s) }
        out += getString(R.string.export_list) to { exportAs(Engine.call("export_station", s) as String, s.optString("name")) }
        out += getString(R.string.play_random) to { playRandom() }
        out += getString(R.string.copy) to { clip = s to null; folderClip = null; act(getString(R.string.copied)) }
        val here = r.place ?: rowPlace()
        if (here != null && r.index >= 0) {
            out += getString(R.string.cut) to {
                clip = s to JSONObject().put("place", here).put("index", r.index)
                folderClip = null
                act(getString(R.string.cut_done))
            }
            if (clip != null) out += getString(R.string.paste) to { paste(here) }
            if (r.place == null) {
                out += getString(R.string.move_up) to { moveStation(here, r.index, true, pos) }
                out += getString(R.string.move_down) to { moveStation(here, r.index, false, pos) }
            }
            out += getString(R.string.delete) to {
                confirm(getString(R.string.delete_ask, s.optString("name"))) {
                    attempt {
                        Engine.call("remove_at", JSONObject().put("place", here).put("index", r.index).put("id", s.optString("id")))
                        act(getString(R.string.deleted))
                    }
                    reload()
                }
            }
        } else if (cur.kind == Kind.MAIN && mainListId != "all-playlists") {
            out += getString(R.string.delete) to {
                confirm(getString(R.string.delete_ask, s.optString("name"))) {
                    Engine.call("remove", JSONObject().put("list", mainListId).put("station", s))
                    act(getString(R.string.deleted))
                    loadMain(keep = true)
                }
            }
        }
        return out
    }

    private fun libActions(r: Row.Lib): List<Pair<String, () -> Unit>> {
        val out = ArrayList<Pair<String, () -> Unit>>()
        val list = r.place.getString("list")
        out += getString(R.string.open) to { openLevel(r.place) }
        if (r.isList) {
            out += getString(R.string.make_main) to { setMain(list) }
            out += getString(R.string.rename) to {
                askText(getString(R.string.rename), getString(R.string.name), r.name) { n ->
                    try { Engine.call("list_rename", JSONObject().put("id", list).put("name", n)); reload() } catch (e: EngineError) { say(e.message ?: "") }
                }
            }
            out += getString(R.string.move_up) to { Engine.call("list_move", JSONObject().put("id", list).put("up", true)); cur.pos--; reload() }
            out += getString(R.string.move_down) to { Engine.call("list_move", JSONObject().put("id", list).put("up", false)); cur.pos++; reload() }
            out += getString(R.string.delete) to {
                confirm(getString(R.string.delete_list_ask, r.name, count(r.count))) {
                    try { Engine.call("list_delete", list); act(getString(R.string.deleted)); reload() } catch (e: EngineError) { say(e.message ?: "") }
                }
            }
        } else {
            out += getString(R.string.new_folder) to { newFolder(r.place) }
            if (clip != null) out += getString(R.string.paste_into) to { paste(r.place) }
            out += getString(R.string.copy_folder) to { folderClip = named(r) to false; clip = null; act(getString(R.string.copied)) }
            out += getString(R.string.cut_folder) to { folderClip = named(r) to true; clip = null; act(getString(R.string.cut_done)) }
            if (folderClip != null) out += getString(R.string.paste_folder_into) to { pasteFolder(r.place) }
            out += getString(R.string.rename) to {
                askText(getString(R.string.rename), getString(R.string.name), r.name) { n ->
                    Engine.call("folder_rename", JSONObject().put("place", r.place).put("name", n)); reload()
                }
            }
            out += getString(R.string.move_up) to { folderMove(r, true) }
            out += getString(R.string.move_down) to { folderMove(r, false) }
            out += getString(R.string.delete) to {
                confirm(getString(R.string.delete_folder_ask, r.name, count(r.count))) {
                    attempt { Engine.call("folder_delete", JSONObject().put("place", r.place).put("name", r.name)); act(getString(R.string.deleted)) }
                    reload()
                }
            }
        }
        if (Engine.call("origin", JSONObject().put("place", r.place)) == true) out += getString(R.string.update_from_directory) to { updateFolders(r.place) }
        out += getString(R.string.add_all_to_list) to { addAll(r.place) }
        out += getString(R.string.export_list) to { export(r.place, r.name) }
        out += getString(R.string.export_folder) to { exportFolder(r.place) }
        return out
    }

    /** A folder's place with its name, so the engine can tell when another one is there by then. */
    private fun named(r: Row.Lib) = JSONObject(r.place.toString()).put("name", r.name)

    private fun folderMove(r: Row.Lib, up: Boolean) {
        val moved = Engine.call("folder_move", JSONObject().put("place", r.place).put("up", up)) as? JSONObject ?: return
        reload()
        val at = cur.rows.indexOfFirst { it is Row.Lib && it.place.toString() == moved.toString() }
        if (at >= 0) goToQuiet(at)
    }

    /** A directory folder one step among the folders of its level; the order is kept. */
    private fun browseMove(pos: Int, up: Boolean) {
        val slots = cur.rows.indices.filter { cur.rows[it] is Row.Folder }
        val to = slots.getOrNull(slots.indexOf(pos) + if (up) -1 else 1) ?: return
        java.util.Collections.swap(cur.rows, pos, to)
        Engine.call("browse_order", JSONObject().put("id", cur.id ?: "").put("ids", JSONArray(slots.map { (cur.rows[it] as Row.Folder).id })))
        rowsChanged()
        goToQuiet(to)
    }

    private fun moveStation(place: JSONObject, index: Int, up: Boolean, pos: Int) {
        val to = (Engine.call("move", JSONObject().put("place", place).put("index", index).put("up", up)) as Number).toInt()
        reload()
        goToQuiet(pos + (to - index))
    }

    /** Focus onto a row that moved with it: no tuning, the station is the same. */
    private fun goToQuiet(i: Int) {
        if (i !in cur.rows.indices) return
        cur.pos = i
        quietRow = i
        list.setSelection(i)
        list.post { list.getChildAt(i - list.firstVisiblePosition)?.let(::accessibilityFocus) }
    }

    private fun paste(place: JSONObject) {
        val (s, cut) = clip ?: return
        val added = Engine.call("paste", JSONObject().put("place", place).put("station", s).put("cut", cut ?: JSONObject.NULL)) == true
        if (added && cut != null) clip = null
        act(getString(if (added) R.string.pasted else R.string.already_there_plain))
        reload()
    }

    private fun pasteFolder(to: JSONObject) {
        val (from, cut) = folderClip ?: return
        try {
            val added = Engine.call("folder_paste", JSONObject().put("from", from).put("place", to).put("cut", cut)) == true
            if (added && cut) folderClip = null
            act(getString(if (added) R.string.pasted else R.string.already_there_plain))
        } catch (e: EngineError) {
            say(e.message ?: "")
        }
        reload()
    }

    private fun newFolder(place: JSONObject) = askText(getString(R.string.new_folder), getString(R.string.name)) { n ->
        if (n.isEmpty()) return@askText
        if (Engine.call("folder_new", JSONObject().put("place", place).put("name", n)) == true) act(getString(R.string.folder_made, n))
        reload()
    }

    private fun addToList(s: JSONObject, tell: (String) -> Unit = { act(it); reload() }) = pickDestination(getString(R.string.add_to_list)) { place, name ->
        val added = Engine.call("add_to", JSONObject().put("place", place).put("station", s)) == true
        tell(getString(if (added) R.string.added_to else R.string.already_there, name))
    }

    /** Every station under a list or folder into another one, without the folders. */
    private fun addAll(from: JSONObject) = pickDestination(getString(R.string.add_all_to_list)) { place, name ->
        val added = (Engine.call("add_all", JSONObject().put("from", from).put("place", place)) as Number).toInt()
        act(getString(R.string.added_n_to, count(added), name))
        reload()
    }

    /** A Browse folder filed whole, its subfolders kept; Update from Directory can follow it later. */
    private fun addFolderToList(r: Row.Folder) = pickDestination(getString(R.string.add_folder_to_list)) { place, _ ->
        say(getString(R.string.adding, r.name))
        Engine.call("add_folder", JSONObject().put("place", place).put("id", r.id).put("name", r.name))
        Engine.schedule()
    }

    private fun updateFolders(place: JSONObject?) {
        try {
            say(Engine.call("update_folders", JSONObject().apply { if (place != null) put("place", place) }) as String)
            Engine.schedule()
        } catch (e: EngineError) {
            say(e.message ?: "")
        }
    }

    /**
     * Where to put something, as a tree: the lists first, then a list's folders, and so on.
     * A level offers its own place first; a place without folders is picked at once.
     */
    private fun pickDestination(title: String, pick: (JSONObject, String) -> Unit) {
        val dests = (Engine.call("destinations") as JSONArray).objects()
        fun path(d: JSONObject) = d.getJSONObject("place").optJSONArray("path")?.let { a -> List(a.length()) { a.getInt(it) } }.orEmpty()
        fun list(d: JSONObject) = d.getJSONObject("place").getString("list")
        fun children(of: JSONObject?) = dests.filter { d ->
            if (of == null) path(d).isEmpty()
            else list(d) == list(of) && path(d).size == path(of).size + 1 && path(d).take(path(of).size) == path(of)
        }
        fun level(of: JSONObject?) {
            val kids = children(of)
            val rows = (if (of != null) listOf(getString(R.string.put_here, of.getString("name"))) else emptyList()) +
                kids.map { if (children(it).isEmpty()) it.getString("name") else getString(R.string.folder_more, it.getString("name")) }
            choose(of?.getString("name") ?: title, rows) { i ->
                val at = if (of != null) i - 1 else i
                if (at < 0) {
                    pick(of!!.getJSONObject("place"), of.getString("name"))
                    return@choose
                }
                val d = kids[at]
                if (children(d).isEmpty()) pick(d.getJSONObject("place"), d.getString("name")) else level(d)
            }
        }
        level(null)
    }

    private fun showDetails(s: JSONObject) {
        val d = AlertDialog.Builder(this)
            .setTitle(s.optString("name"))
            .setMessage(Engine.call("details", s) as String)
            .setPositiveButton(R.string.close, null)
            .show()
        details = s.optString("id") to d
        Engine.schedule()
    }

    private fun openUrl(url: String) {
        try { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } catch (_: Exception) { say(getString(R.string.no_browser)) }
    }

    private fun editStation(s: JSONObject) {
        val f = Form(this)
        val name = f.text(getString(R.string.name), s.optString("name"))
        val url = f.text(getString(R.string.address), s.optString("url"), InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI)
        val info = f.text(getString(R.string.info), s.optString("info"))
        nameButton(f, name, url)
        askForm(getString(R.string.edit_station), f, android.R.string.ok) {
            Engine.call("edit", JSONObject().put("id", s.optString("id")).put("name", name.text).put("url", url.text).put("info", info.text))
            act(getString(R.string.saved))
            reload()
        }
    }

    private fun replaceStream(original: JSONObject, stream: JSONObject) {
        val id = original.optString("id")
        val oldAddress = original.optString("url")
        val address = stream.optString("url")
        confirm(getString(R.string.replace_stream_ask, original.optString("name"), address)) {
            val request = JSONObject().put("original", original).put("url", address)
            try {
                if (Engine.call("replace_stream", request) == true) {
                    // Filtered screens keep snapshots of rows, so refresh their saved address too.
                    for (screen in stack) for (row in screen.rows) {
                        if (row is Row.Station && row.s.optString("id") == id && row.s.optString("url") == oldAddress) {
                            row.s.put("url", address)
                        }
                    }
                    back()
                    say(getString(R.string.stream_replaced))
                } else say(getString(R.string.station_changed))
            } catch (e: EngineError) {
                say(e.message ?: getString(R.string.not_saved))
            }
        }
    }

    /** Edit Station's own settings: equalizer, channels, buffer, title delay, recognition, scrobbling. */
    private fun stationSound(s: JSONObject) {
        val id = s.optString("id")
        val o = Engine.call("station_settings", id) as JSONObject
        val f = Form(this)
        val global = getString(R.string.use_global)
        // Each choice with the value it saves.
        fun pick(title: Int, key: String, values: List<Pair<String, Any>>): () -> Unit {
            val all = listOf(global to JSONObject.NULL) + values
            val at = choice(f, getString(title), all.map { it.first }, all.indexOfFirst { it.second.toString() == (o.opt(key) ?: JSONObject.NULL).toString() })
            return { o.put(key, all[at()].second) }
        }
        val presets = (Engine.call("presets") as JSONArray).objects().map { it.getString("name") to JSONObject().put("preset", it.getString("id")) }
        val own = Engine.settings.optJSONObject("eq")?.optJSONArray("saved")?.objects().orEmpty().map { it.getString("name") }
            .map { getString(R.string.saved_preset, it) to JSONObject().put("saved", it) }
        val onOff = listOf(getString(R.string.on) to true, getString(R.string.off) to false)
        val picks = listOf(
            pick(R.string.equalizer, "eq", listOf(getString(R.string.off) to "off") + presets + own),
            pick(R.string.channels, "channels", listOf(getString(R.string.stereo) to "stereo", getString(R.string.mono) to "mono", getString(R.string.left) to "left", getString(R.string.right) to "right")),
            pick(R.string.recognize, "recognition", onOff),
            pick(R.string.scrobble, "scrobble", onOff),
        )
        val minutes = f.text(getString(R.string.station_timeshift), if (o.isNull("timeshift_minutes")) "" else o.getInt("timeshift_minutes").toString(), InputType.TYPE_CLASS_NUMBER)
        val delay = f.number(getString(R.string.title_delay), o.optInt("metadata_offset_seconds", 0))
        val hideTitles = f.check(getString(R.string.hide_titles), o.optBoolean("hide_titles"))
        askForm(getString(R.string.station_sound) + ": " + s.optString("name"), f, android.R.string.ok) {
            picks.forEach { it() }
            o.put("timeshift_minutes", minutes.text.toString().toIntOrNull()?.coerceIn(1, 240) ?: JSONObject.NULL)
            val d = delay.text.toString().toIntOrNull()?.coerceIn(-30, 30) ?: 0
            o.put("metadata_offset_seconds", if (d == 0) JSONObject.NULL else d)
            o.put("hide_titles", hideTitles.isChecked)
            Engine.call("set_station_settings", JSONObject().put("id", id).put("settings", o))
            act(getString(R.string.saved))
        }
    }

    // ---- schedules ----

    private fun scheduleRows(): MutableList<Row> {
        return (Engine.call("schedules") as JSONArray).objects().map { e ->
            val what = getString(if (e.optBoolean("alarm")) R.string.alarm else R.string.recording)
            val parts = mutableListOf(
                e.getJSONObject("station").optString("name"), what,
                // The next start of one that repeats; when a finished one began.
                timeText(if (e.isNull("next")) e.optLong("start_unix") else e.getLong("next")),
            )
            if (!e.optBoolean("alarm")) parts += getString(R.string.minutes_n, e.optInt("duration_minutes"))
            parts += e.optString("repeat")
            if (!e.optBoolean("enabled")) parts += getString(R.string.off)
            Row.Item(parts.joinToString(", "), e.getString("id")) as Row
        }.toMutableList()
    }

    private fun timeText(unix: Long): String = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(unix * 1000))

    private fun openSchedules() {
        push(Screen(Kind.SCHEDULES, getString(R.string.schedules)).also { it.rows = scheduleRows() })
        if (cur.rows.isEmpty()) say(getString(R.string.no_schedules))
    }

    private fun scheduleActions(r: Row.Item): List<Pair<String, () -> Unit>> = listOf(
        getString(R.string.turn_on_off) to { Engine.call("schedule_toggle", r.id); Alarms.sync(this); reload() },
        getString(R.string.edit_schedule) to { scheduleForm((Engine.call("schedules") as JSONArray).objects().first { it.getString("id") == r.id }) },
        getString(R.string.delete) to { Engine.call("schedule_remove", r.id); Alarms.sync(this); act(getString(R.string.deleted)); reload() },
    )

    /** Schedule a recording (or an alarm) of a station: date, time, then how long and how often. */
    private fun scheduleFor(s: JSONObject) = pickTime(System.currentTimeMillis() / 1000) {
        scheduleForm(JSONObject().put("station", s).put("start_unix", it).put("duration_minutes", 60).put("repeat", "once"))
    }

    private fun pickTime(from: Long, picked: (Long) -> Unit) {
        val c = Calendar.getInstance().apply { timeInMillis = from * 1000 }
        DatePickerDialog(this, { _, y, m, d ->
            c.set(y, m, d)
            TimePickerDialog(this, { _, h, min ->
                c.set(Calendar.HOUR_OF_DAY, h); c.set(Calendar.MINUTE, min); c.set(Calendar.SECOND, 0)
                picked(c.timeInMillis / 1000)
            }, c.get(Calendar.HOUR_OF_DAY), c.get(Calendar.MINUTE), android.text.format.DateFormat.is24HourFormat(this)).show()
        }, c.get(Calendar.YEAR), c.get(Calendar.MONTH), c.get(Calendar.DAY_OF_MONTH)).show()
    }

    /** A schedule's fields: a new one, or (with an id) one to change. */
    private fun scheduleForm(e: JSONObject) {
        val f = Form(this)
        val new = !e.has("id")
        if (!new) f.button(getString(R.string.schedule_station, e.getJSONObject("station").optString("name"))) { b ->
            val stations = (Engine.call("schedule_stations") as JSONArray).objects()
            if (stations.isEmpty()) return@button
            choose(getString(R.string.schedule_station_pick), stations.map { it.optString("name") }) {
                e.put("station", stations[it])
                b.text = getString(R.string.schedule_station, stations[it].optString("name"))
            }
        }
        f.button(getString(R.string.schedule_start, timeText(e.getLong("start_unix")))) { b ->
            pickTime(e.getLong("start_unix")) { e.put("start_unix", it); b.text = getString(R.string.schedule_start, timeText(it)) }
        }
        val minutes = f.number(getString(R.string.duration), e.getInt("duration_minutes"))
        val repeats = listOf("once", "daily", "weekly")
        val repeat = choice(f, getString(R.string.repeat), listOf(getString(R.string.once), getString(R.string.daily), getString(R.string.weekly)), repeats.indexOf(e.getString("repeat")))
        val alarm = f.check(getString(R.string.alarm_instead), e.optBoolean("alarm"))
        val enabled = if (new) null else f.check(getString(R.string.on), e.optBoolean("enabled"))
        val title = if (new) getString(R.string.schedule) + ": " + e.getJSONObject("station").optString("name") else getString(R.string.edit_schedule)
        askForm(title, f, if (new) R.string.add else android.R.string.ok) {
            e.put("duration_minutes", minutes.text.toString().toIntOrNull()?.coerceIn(1, 24 * 60) ?: 60)
            e.put("repeat", repeats[repeat()]).put("alarm", alarm.isChecked)
            if (enabled != null) e.put("enabled", enabled.isChecked)
            Engine.call(if (new) "schedule_add" else "schedule_set", e)
            Alarms.sync(this)
            act(getString(if (new) R.string.scheduled else R.string.saved))
            if (cur.kind == Kind.SCHEDULES) reload()
            if (!Alarms.exactAllowed(this) && Build.VERSION.SDK_INT >= 31) {
                say(getString(R.string.allow_alarms))
                try {
                    startActivity(Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, Uri.parse("package:$packageName")))
                } catch (_: ActivityNotFoundException) {
                    // Some TVs have no such screen: what to allow has been said.
                }
            }
        }
    }

    // ---- menu ----

    private fun seekStep() = Engine.settings.optJSONObject("timeshift")?.optInt("seek_step_seconds", 15) ?: 15

    /** The player: also TalkBack actions on the now-playing line. */
    private fun playerCommands(): List<Pair<String, () -> Unit>> {
        val p = Engine.playing
        val out = ArrayList<Pair<String, () -> Unit>>()
        out += getString(if (Engine.sounding) R.string.pause else R.string.play) to { Engine.toggle() }
        if (p != null) out += getString(R.string.stop) to { Engine.stop() }
        out += getString(R.string.back_n, seekStep()) to { Engine.run("seek", -1) }
        out += getString(R.string.forward_n, seekStep()) to { Engine.run("seek", 1) }
        out += getString(R.string.go_live) to { Engine.run("live") }
        out += getString(R.string.prev_station) to { Engine.run("prev_station") }
        out += getString(R.string.next_station) to { Engine.run("next_station") }
        if (p != null && Engine.call("is_receiver") == true) out += getString(R.string.tune_receiver) to { tuneReceiver() }
        out += getString(R.string.volume_up) to { volumeBy(5) }
        out += getString(R.string.volume_down) to { volumeBy(-5) }
        out += getString(R.string.faster) to { speedBy(0.01) }
        out += getString(R.string.slower) to { speedBy(-0.01) }
        out += getString(R.string.mute) to { act(getString(if (Engine.call("mute") == true) R.string.muted else R.string.unmuted)) }
        out += getString(if (Engine.recording) R.string.stop_recording else R.string.record) to { Engine.run("record") }
        if (p != null) out += getString(R.string.playing_details) to { showDetails(p) }
        if (p != null) out += getString(R.string.history) to { Engine.call("history", p); Engine.schedule() }
        out += getString(R.string.say_playing) to { say(Engine.line.ifEmpty { getString(R.string.stopped) }) }
        return out
    }

    private fun player() = commands(getString(R.string.player), playerCommands())

    /** Changing the volume unmutes: the listener wants to hear it. */
    private fun volumeBy(delta: Int) {
        val wasMuted = Engine.call("muted") == true
        val v = (Engine.call("volume", JSONObject().put("delta", delta)) as Number).toInt()
        act(getString(if (wasMuted) R.string.unmuted_volume_n else R.string.volume_n, v))
    }

    /** Time-shift speed, 0.5x to 2x: faster catches up to live, slower falls behind it. Null = normal. */
    private fun speedBy(delta: Double?) {
        val arg = if (delta == null) JSONObject().put("set", 1.0) else JSONObject().put("delta", delta)
        val v = (Engine.call("speed", arg) as Number).toDouble()
        act(getString(R.string.speed_n, String.format(java.util.Locale.ROOT, "%.2f", v)))
    }

    private fun menu() {
        val out = ArrayList<Pair<String, () -> Unit>>()
        out += getString(R.string.player) to { player() }
        out += getString(R.string.timeshift_menu) to { timeshiftMenu() }
        out += getString(R.string.recording_menu) to { recordingMenu() }
        out += getString(R.string.sound_menu) to { soundMenu() }
        out += getString(R.string.list_menu) to { listMenu() }
        val screen = cur
        if (screen.scan != null) {
            if (screen.loading) out += getString(R.string.cancel_detection) to {
                cancelScan(screen)
                say(getString(R.string.detection_cancelled))
            } else out += getString(R.string.refresh_results) to { scan(screen) }
        }
        if (Engine.call("is_receiver") == true) out += getString(R.string.tune_receiver) to { tuneReceiver() }
        if (cur.kind == Kind.SEARCH) {
            if (recentNames().isNotEmpty()) out += getString(R.string.recent_searches) to { recentSearches() }
            out += getString(R.string.search_filters) to { searchFilters() }
        }
        if (cur.kind == Kind.BROWSE && cur.id != null) out += getString(R.string.sort) to { browseSort() }
        out += getString(R.string.schedules) to { openSchedules() }
        out += getString(R.string.settings) to { startActivity(Intent(this, SettingsActivity::class.java)) }
        out += getString(R.string.check_now) to { Updater.check(this, quiet = false, say = ::say) }
        out += getString(R.string.help) to { showText(getString(R.string.help), asset("README.md")) }
        out += getString(R.string.changelog) to { showText(getString(R.string.changelog), asset("CHANGELOG.md")) }
        out += getString(R.string.report_issue) to { reportIssue() }
        out += getString(R.string.about) to { about() }
        commands(getString(R.string.menu), out)
    }

    private fun timeshiftMenu() = commands(getString(R.string.timeshift_menu), listOf(
        getString(R.string.pause_resume) to { Engine.toggle() },
        getString(R.string.back_n, seekStep()) to { Engine.run("seek", -1) },
        getString(R.string.forward_n, seekStep()) to { Engine.run("seek", 1) },
        getString(R.string.buffer_start) to { Engine.run("seek_start") },
        getString(R.string.go_live) to { Engine.run("live") },
        getString(R.string.prev_song) to { Engine.run("segment", false) },
        getString(R.string.next_song) to { Engine.run("segment", true) },
        getString(R.string.faster) to { speedBy(0.01) },
        getString(R.string.slower) to { speedBy(-0.01) },
        getString(R.string.normal_speed) to { speedBy(null) },
    ))

    private fun recordingMenu() {
        val songs = Engine.settings.optJSONObject("recording")?.optBoolean("split_songs") == true
        commands(getString(R.string.recording_menu), listOf(
            getString(if (Engine.recording) R.string.stop_recording else R.string.record) to { Engine.run("record") },
            getString(R.string.pause_recording) to { Engine.run("record_pause") },
            getString(if (songs) R.string.record_songs_off else R.string.record_songs_on) to {
                val on = Engine.call("record_songs") == true
                Engine.reloadSettings()
                act(getString(if (on) R.string.record_songs_now_on else R.string.record_songs_now_off))
            },
            getString(R.string.save_buffer) to { Engine.run("save_buffer") },
            getString(R.string.save_song) to { Engine.run("write_segment", "current") },
            getString(R.string.save_prev_song) to { Engine.run("write_segment", "previous") },
            getString(R.string.save_next_song) to { Engine.run("write_segment", "next") },
            getString(R.string.save_all_songs) to { Engine.run("write_segment", "all") },
            getString(R.string.where_recordings) to { say(Engine.settings.optJSONObject("recording")?.optString("dir").orEmpty()) },
        ))
    }

    private fun soundMenu() = commands(getString(R.string.sound_menu), listOf(
        getString(R.string.volume) to { volumeDialog() },
        getString(R.string.mute) to { act(getString(if (Engine.call("mute") == true) R.string.muted else R.string.unmuted)) },
        getString(R.string.equalizer) to { equalizer() },
        getString(R.string.channels) to {
            val values = listOf("stereo", "mono", "left", "right")
            val labels = listOf(getString(R.string.stereo), getString(R.string.mono), getString(R.string.left), getString(R.string.right))
            choose(getString(R.string.channels), labels, values.indexOf(Engine.settings.optString("channels")).coerceAtLeast(0)) {
                // Fresh: the engine changes some settings by itself, such as schedules.
                Engine.saveSettings((Engine.call("settings") as JSONObject).put("channels", values[it]))
                act(labels[it])
            }
        },
        getString(R.string.sleep) to { sleepDialog() },
    ))

    /** The sound for a finished search, when it is on. */
    private fun chime() {
        if (!Engine.settings.optBoolean("search_sound")) return
        try {
            val tone = ToneGenerator(AudioManager.STREAM_MUSIC, 40)
            tone.startTone(ToneGenerator.TONE_PROP_ACK, 200)
            list.postDelayed(tone::release, 600)
        } catch (_: RuntimeException) {
            // No free audio track: the count is spoken anyway.
        }
    }

    private fun listMenu() {
        val out = ArrayList<Pair<String, () -> Unit>>()
        val here = rowPlace()
        if (cur.scan !is StreamScan.Replacement) out += getString(R.string.filter) to { filterList() }
        out += getString(R.string.go_playing) to { goPlaying() }
        if (cur.scan !is StreamScan.Replacement) out += getString(R.string.play_random) to { playRandom() }
        if (here != null) {
            out += getString(R.string.new_folder) to { newFolder(here) }
            if (clip != null) out += getString(R.string.paste) to { paste(here) }
            if (folderClip != null) out += getString(R.string.paste_folder) to { pasteFolder(here) }
        }
        out += getString(R.string.new_list) to { newList() }
        out += getString(R.string.update_directory_folders) to { updateFolders(null) }
        out += getString(R.string.import_playlist) to { importPlaylist() }
        out += getString(R.string.import_folder) to { importFolder() }
        val exportPlace = cur.place ?: place(mainListId).takeIf { cur.kind == Kind.MAIN }
        if (exportPlace != null) {
            val id = exportPlace.getString("list")
            if (exportPlace.optJSONArray("path")?.length() == 0) {
                val view = JSONObject().put("id", id).put("legacy_main", cur.kind == Kind.MAIN)
                val flat = Engine.call("playlist_view", view) as? Boolean
                if (flat != null) out += getString(if (flat) R.string.grouped_playlist else R.string.flat_playlist) to {
                    val nowFlat = Engine.call("toggle_playlist_view", view) == true
                    if (stack.size == 1) loadMain() else reload()
                    act(getString(if (nowFlat) R.string.flat_playlist else R.string.grouped_playlist))
                }
            }
            out += getString(R.string.add_all_to_list) to { addAll(exportPlace) }
            out += getString(R.string.export_list) to { export(exportPlace, cur.title) }
            out += getString(R.string.export_folder) to { exportFolder(exportPlace) }
        }
        commands(getString(R.string.list_menu), out)
    }

    private fun goPlaying() {
        val id = Engine.playing?.optString("id") ?: return say(getString(R.string.stopped))
        val i = cur.rows.indexOfFirst { it is Row.Station && it.s.optString("id") == id }
        if (i >= 0) return goToQuiet(i)
        // In a folder: open the levels down to it, so that Back goes up one by one.
        val from = cur.place ?: return say(getString(R.string.not_in_list))
        val at = stationsUnder(from).firstOrNull { it is Row.Station && it.s.optString("id") == id } as? Row.Station
            ?: return say(getString(R.string.not_in_list))
        val inList = at.place!!.getString("list")
        val path = at.place.getJSONArray("path").let { a -> List(a.length()) { a.getInt(it) } }
        val open = if (from.getString("list") == inList) from.getJSONArray("path").length() else -1
        for (depth in open + 1..path.size) {
            val p = place(inList, JSONArray(path.take(depth)))
            val (title, rows) = levelRows(p)
            stack.add(Screen(Kind.LEVEL, title, place = p).also { it.rows = rows })
        }
        // A list in flat view has its own order.
        cur.pos = cur.rows.indexOfFirst { it is Row.Station && it.s.optString("id") == id }.coerceAtLeast(0)
        show()
    }

    /** Any station of this list but the one playing. */
    private fun playRandom() {
        val at = (Engine.call("random") as? Number)?.toInt() ?: return say(getString(R.string.empty))
        val pos = dial.indexOf(at)
        goToQuiet(pos)
        Engine.run("play", station(pos))
    }

    /** The frequency, mode and filters of the web receiver that is playing. */
    private fun tuneReceiver() {
        val start = try { Engine.call("receiver") as JSONObject } catch (e: EngineError) { return say(e.message ?: "") }
        if (!start.optBoolean("tunable")) {
            val why = "${getString(R.string.receiver_locked)}. ${start.getString("summary")}"
            // Its listeners can still ask somebody who may tune it.
            return if (start.optBoolean("chat")) receiverChat(why) else say(why)
        }
        val f = Form(this)
        fun others(r: JSONObject) = if (r.isNull("others")) null else getString(R.string.other_listeners, r.getInt("others"))
        if (start.optBoolean("shared")) f.para(listOfNotNull(getString(R.string.receiver_shared), others(start)).joinToString(" "))
        // Says each change; the details below change every second and stay quiet.
        val said = f.said(start.getString("text"))
        lateinit var number: EditText
        // The frequency asked for last, or the one it was found on.
        var at = start.getString("number")
        var now = start
        // The receiver still reports the old state this long after a change.
        var asked = 0L
        fun moved(to: String) {
            asked = SystemClock.uptimeMillis()
            at = to
            number.setText(at)
        }
        fun change(name: String, value: Any?): Boolean = try {
            Engine.call("receiver_change", JSONObject().put(name, value ?: JSONObject.NULL))
            asked = SystemClock.uptimeMillis()
            true
        } catch (e: EngineError) {
            said.speak(e.message ?: "")
            false
        }
        fun tune(arg: JSONObject) {
            try {
                val text = Engine.call("receiver_tune", arg) as String
                said.speak(text)
                // What follows the unit is the mode.
                moved(text.substringBefore(' '))
                Engine.schedule()
            } catch (e: EngineError) {
                said.speak(e.message ?: "")
            }
        }

        // Each button says its value, and goes away while the receiver does not have it: a receiver
        // changes some by itself, and another band has other controls.
        class Control(val view: Button, val extra: Boolean, val label: (JSONObject) -> String?)
        val controls = ArrayList<Control>()
        var extra = false
        var extras = false
        fun paint(texts: Boolean) {
            for (c in controls) {
                val text = c.label(now)
                c.view.visibility = if (text != null && (extra || !c.extra)) View.VISIBLE else View.GONE
                if (texts && text != null && c.view.text.toString() != text) c.view.text = text
            }
        }
        fun control(label: (JSONObject) -> String?, pick: (Button) -> Unit) { controls += Control(f.button(label(start).orEmpty(), pick), extras, label) }
        fun named(title: String, value: String) = "$title: $value"
        fun ids(key: String) = now.getJSONArray(key).objects()
        fun names(key: String) = now.getJSONArray(key).strings()
        fun nameIn(all: JSONArray, id: String, none: Int) = all.objects().firstOrNull { it.getString("id") == id }?.getString("name") ?: getString(none)
        /** One of a list of names, picked by its place. */
        fun numbered(list: String, one: String, key: String, least: Int, title: (JSONObject) -> String, words: String? = null) {
            fun value(r: JSONObject) = if (r.isNull(one)) null else r.getJSONArray(list).optString(r.getInt(one))
            control({ r -> if (r.getJSONArray(list).length() < least) null else named(title(r), value(r) ?: getString(R.string.none_picked)) }) { b ->
                val all = names(list)
                choose(title(now), all, if (now.isNull(one)) 0 else now.getInt(one)) {
                    if (change(key, it)) {
                        b.text = named(title(now), all[it])
                        if (words != null) said.speak(words)
                    }
                }
            }
        }

        // OpenWebRX: the radio itself moves, for everyone on it.
        numbered("bands", "band", "band", 1, { r -> if (r.optInt("others") > 0) getString(R.string.receiver_band_shared) else getString(R.string.receiver_band) }, getString(R.string.changing_band))
        numbered("programmes", "programme", "programme", 1, { getString(R.string.receiver_programme) })
        /** Up, down, or "spot": the best spot of this station. Again stops it. */
        fun seek(what: Any) = try {
            val r = Engine.call("receiver_seek", what) as JSONObject
            if (!r.isNull("number")) moved(r.getString("number"))
            said.speak(r.getString("text"))
            Engine.schedule()
        } catch (e: EngineError) { said.speak(e.message ?: "") }
        control({ if (it.optBoolean("can_seek")) getString(R.string.seek_up) else null }) { seek(true) }
        control({ if (it.optBoolean("can_seek")) getString(R.string.seek_down) else null }) { seek(false) }
        waiting["seek"] = { e ->
            if (e.has("number")) moved(e.getString("number"))
            if (!e.isNull("text")) said.speak(e.getString("text"))
        }
        val automatic = getString(R.string.automatic)
        var by: Int? = null
        fun stepName(step: Int?) = if (step == null) automatic else getString(R.string.khz, java.math.BigDecimal(step).movePointLeft(3).stripTrailingZeros().toPlainString())
        fun step(up: Boolean) = tune(JSONObject().put("up", up).apply { if (by != null) put("by", by) })
        f.button(getString(R.string.tune_up)) { step(true) }
        f.button(getString(R.string.tune_down)) { step(false) }
        f.button(named(getString(R.string.tune_step), automatic)) { b ->
            val steps = listOf<Int?>(null) + now.getJSONArray("steps").let { a -> List(a.length()) { a.getInt(it) } }
            choose(getString(R.string.tune_step), steps.map(::stepName), steps.indexOf(by).coerceAtLeast(0)) { by = steps[it]; b.text = named(getString(R.string.tune_step), stepName(by)) }
        }
        number = f.text(getString(R.string.frequency_in, start.getString("unit")), at, InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL)
        val numberLabel = f.box.getChildAt(f.box.childCount - 2) as TextView
        // Nothing new typed: it is tuned there, so look for its best spot.
        f.button(getString(R.string.tune_to)) { if (number.text.toString() == at) seek("spot") else tune(JSONObject().put("text", number.text.toString())) }
        control({ if (it.optBoolean("can_seek")) getString(R.string.best_spot) else null }) { seek("spot") }
        val mode = getString(R.string.receiver_mode)
        control({ r -> if (r.getJSONArray("modes").length() == 0) null else named(mode, nameIn(r.getJSONArray("modes"), r.optString("mode"), R.string.automatic)) }) { b ->
            val modes = ids("modes")
            choose(mode, modes.map { it.getString("name") }, modes.indexOfFirst { it.getString("id") == now.optString("mode") }.coerceAtLeast(0)) {
                b.text = named(mode, modes[it].getString("name"))
                tune(JSONObject().put("mode", modes[it].getString("id")))
            }
        }
        control({ if (it.optBoolean("directory")) getString(R.string.frequency_directory) else null }) { frequencyDirectory(said) { tune(it) } }
        control({ if (it.optBoolean("chat")) getString(R.string.receiver_chat) else null }) { receiverChat() }
        waiting["chat"] = { e -> said.speak(e.getString("text")) }
        if (start.optBoolean("savable")) f.button(getString(R.string.favorite_frequency)) {
            said.speak(try {
                getString(if (Engine.call("receiver_favorite") == true) R.string.added_favorite else R.string.already_there_plain)
            } catch (e: EngineError) { e.message ?: "" })
        }
        if (start.optBoolean("savable")) for ((label, use) in listOf<Pair<Int, (JSONObject) -> Unit>>(
            R.string.list_frequency to { s -> addToList(s) { said.speak(it) } },
            R.string.copy_address to { s -> copyText(s.getString("url")) { said.speak(it) } },
        )) f.button(getString(label)) {
            try { use(Engine.call("receiver_station") as JSONObject) } catch (e: EngineError) { said.speak(e.message ?: "") }
        }
        lateinit var decodedTitle: TextView
        lateinit var decoded: TextView
        lateinit var mono: CheckBox
        fun paintRest() {
            mono.visibility = if (extra && !now.isNull("mono")) View.VISIBLE else View.GONE
            val reads = if (extra && now.getJSONArray("decoders").length() > 0) View.VISIBLE else View.GONE
            decodedTitle.visibility = reads
            decoded.visibility = reads
        }
        f.button(getString(R.string.more_controls)) { b ->
            extra = !extra
            b.text = getString(if (extra) R.string.fewer_controls else R.string.more_controls)
            paint(false)
            paintRest()
        }

        extras = true
        val width = getString(R.string.filter_width)
        control({ r -> if (r.getJSONArray("widths").length() == 0) null else named(width, if (r.isNull("width")) automatic else getString(R.string.khz, r.getString("width"))) }) { b ->
            fun set(to: String) {
                if (change("width", to)) b.text = named(width, if (to.isEmpty()) automatic else getString(R.string.khz, to))
            }
            val widths = names("widths")
            val chosen = if (now.isNull("width")) 0 else (widths.indexOf(now.getString("width")) + 1).takeIf { it > 0 } ?: (widths.size + 1)
            choose(width, listOf(automatic) + widths.map { getString(R.string.khz, it) } + getString(R.string.other_width), chosen) {
                when (it) {
                    0 -> set("")
                    widths.size + 1 -> askText(width, getString(R.string.filter_width_khz), if (now.isNull("width")) "" else now.getString("width"), InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL, ::set)
                    else -> set(widths[it - 1])
                }
            }
        }
        control({ r -> r.optJSONArray("edges")?.let { getString(R.string.filter_edges, it.getString(0), it.getString(1)) } }) { b ->
            val ends = now.optJSONArray("edges") ?: return@control
            val form = Form(this)
            val signed = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_SIGNED
            val low = form.text(getString(R.string.low_cut), ends.getLong(0).toString(), signed)
            val high = form.text(getString(R.string.high_cut), ends.getLong(1).toString(), signed)
            askForm(getString(R.string.filter_cuts), form, android.R.string.ok) {
                Engine.call("receiver_change", JSONObject().put("edges", JSONArray(listOf(low.text.toString(), high.text.toString()))))
                asked = SystemClock.uptimeMillis()
                val text = getString(R.string.filter_edges, low.text, high.text)
                b.text = text
                said.speak(text)
            }
        }
        numbered("antennas", "antenna", "antenna", 2, { getString(R.string.receiver_antenna) })
        // FM-DX: the tuner's own filters, by the names its page gives them.
        val off = getString(R.string.off)
        val on = getString(R.string.on)
        fun filterNames(r: JSONObject) = r.getJSONArray("filters").objects().map { "${it.getString("name")} ${if (it.optBoolean("on")) on else off}" }
        val tunerFilters = getString(R.string.tuner_filters)
        control({ r -> filterNames(r).takeIf { it.isNotEmpty() }?.let { named(tunerFilters, it.joinToString(", ")) } }) {
            choose(tunerFilters, filterNames(now)) { i ->
                val one = ids("filters")[i]
                val turned = !one.optBoolean("on")
                if (change("filter", JSONArray(listOf(i, turned)))) said.speak("${one.getString("name")} ${if (turned) on else off}")
            }
        }
        val squelch = getString(R.string.squelch)
        control({ r -> if (r.getJSONArray("squelches").length() == 0) null else named(squelch, if (r.isNull("squelch")) off else getString(R.string.dbm, r.getInt("squelch"))) }) { b ->
            val levels = now.getJSONArray("squelches").let { a -> List(a.length()) { a.getInt(it) } }
            val all = listOf(off) + levels.map { getString(R.string.dbm, it) }
            choose(squelch, all, if (now.isNull("squelch")) 0 else levels.indexOf(now.getInt("squelch")) + 1) {
                if (change("squelch", levels.getOrNull(it - 1))) b.text = named(squelch, all[it])
            }
        }
        val decoder = getString(R.string.text_decoder)
        control({ r -> if (r.getJSONArray("decoders").length() == 0) null else named(decoder, nameIn(r.getJSONArray("decoders"), r.optString("decoder"), R.string.off)) }) { b ->
            val decoders = ids("decoders")
            val all = listOf(off) + decoders.map { it.getString("name") }
            choose(decoder, all, decoders.indexOfFirst { it.getString("id") == now.optString("decoder") } + 1) {
                if (change("decoder", decoders.getOrNull(it - 1)?.getString("id"))) b.text = named(decoder, all[it])
            }
        }
        val tone = getString(R.string.decoder_tone)
        control({ r -> if (r.getJSONArray("decoders").length() == 0) null else named(tone, getString(R.string.hz, r.optString("tone"))) }) { b ->
            askText(tone, getString(R.string.decoder_tone_hz), now.optString("tone"), InputType.TYPE_CLASS_NUMBER) {
                if (change("tone", it)) b.text = named(tone, getString(R.string.hz, it))
            }
        }
        mono = f.check(getString(R.string.force_mono), start.optBoolean("mono"))
        mono.setOnClickListener { change("mono", mono.isChecked) }
        decodedTitle = f.heading(getString(R.string.decoded_text))
        decoded = f.para("")
        val details = f.para("")
        paint(true)
        paintRest()

        val dialog = AlertDialog.Builder(this).setTitle(R.string.tune_receiver).setView(f.scroll).setPositiveButton(R.string.close, null)
            .setOnDismissListener {
                waiting -= "seek"
                waiting -= "frequencies"
                waiting -= "chat"
                Engine.call("receiver_seek")
                // A frequency may have been saved to the list on screen.
                if (cur.kind == Kind.LEVEL || cur.kind == Kind.MAIN) reload()
            }.show()
        var refused = false
        fun refresh() {
            if (!dialog.isShowing || isDestroyed) return
            details.text = try {
                val r = Engine.call("receiver") as JSONObject
                val failed = r.optBoolean("refused") && !refused
                if (failed) said.speak("${getString(R.string.receiver_refused)}, ${r.getString("text")}")
                refused = r.optBoolean("refused")
                now = r
                if (!r.optBoolean("waiting") && (refused || SystemClock.uptimeMillis() - asked > RECEIVER_SETTLES_MS)) {
                    if (r.getString("number") != at) {
                        // Somebody else tuned it. A number being typed stays.
                        if (number.text.toString() == at) number.setText(r.getString("number"))
                        at = r.getString("number")
                        if (!failed) said.speak(getString(R.string.receiver_moved, r.getString("text")))
                    }
                    paint(true)
                    paintRest()
                    // Another band can be in another unit.
                    getString(R.string.frequency_in, r.getString("unit")).let { if (numberLabel.text.toString() != it) numberLabel.text = it }
                    if (!r.isNull("mono")) mono.isChecked = r.getBoolean("mono")
                }
                if (decoded.text.toString() != r.getString("decoded")) decoded.text = r.getString("decoded")
                fun line(key: String, words: Int) = if (r.isNull(key)) null else getString(words, r.getString(key))
                listOfNotNull(
                    r.getString("text"),
                    if (r.isNull("band")) null else getString(R.string.band_line, r.getJSONArray("bands").optString(r.getInt("band"))),
                    line("station", R.string.station_line),
                    line("code", R.string.code_line),
                    line("distance", R.string.distance_line),
                    if (r.isNull("stereo")) null else getString(if (r.getBoolean("stereo")) R.string.stereo else R.string.mono),
                    line("signal", R.string.signal),
                    others(r),
                    line("range", R.string.receiver_range),
                ).joinToString("\n")
            } catch (e: EngineError) { e.message }
            f.scroll.postDelayed(::refresh, 1000)
        }
        refresh()
    }

    /** What listeners of the receiver playing write to each other. Only Send sends. [note] is said first. */
    private fun receiverChat(note: String = "") {
        val start = try { Engine.call("chat") as JSONObject } catch (e: EngineError) { return say(e.message ?: "") }
        val f = Form(this)
        val said = f.said("")
        val name = f.text(getString(R.string.chat_name), start.getString("name"))
        val text = f.text(getString(R.string.chat_message), "", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES)
        var sent = ""
        f.button(getString(R.string.chat_send)) {
            try {
                Engine.call("chat_write", JSONObject().put("name", name.text.toString()).put("text", text.text.toString()))
                sent = text.text.toString()
                text.setText("")
                Engine.schedule()
            } catch (e: EngineError) { said.speak(e.message ?: "") }
        }
        if (start.optBoolean("can_ask")) f.button(getString(R.string.chat_ask)) {
            askText(getString(R.string.chat_ask), getString(R.string.frequency_in, start.getString("unit")), type = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL) {
                text.setText(getString(R.string.chat_ask_text, Engine.call("chat_wish", it) as String))
                text.requestFocus()
            }
        }
        f.heading(getString(R.string.chat_messages))
        // Newest first. A line stays the same view, so TalkBack keeps its place.
        val top = f.box.childCount
        val views = HashMap<Long, TextView>()
        val before = waiting["chat"]
        waiting["chat"] = { e ->
            said.speak(e.getString("text"))
            // Back in the box, to send again.
            if (e.optBoolean("refused") && text.text.isEmpty()) text.setText(sent)
        }
        val dialog = AlertDialog.Builder(this).setTitle(R.string.chat_title).setView(f.scroll).setPositiveButton(R.string.close, null)
            .setOnDismissListener { if (before == null) waiting -= "chat" else waiting["chat"] = before }.show()
        if (note.isNotEmpty()) said.postDelayed({ said.speak(note) }, 500)
        fun refresh() {
            if (!dialog.isShowing || isDestroyed) return
            try {
                val lines = (Engine.call("chat") as JSONObject).getJSONArray("lines").objects()
                val seqs = lines.map { it.getLong("seq") }.toSet()
                for (gone in views.keys - seqs) f.box.removeView(views.remove(gone))
                for (l in lines) views.getOrPut(l.getLong("seq")) {
                    TextView(this).apply {
                        this.text = l.getString("text")
                        isFocusable = true
                        minHeight = dp(48)
                        f.box.addView(this, top)
                    }
                }
            } catch (_: EngineError) {
                // Connecting again: what is shown stays.
            }
            f.scroll.postDelayed(::refresh, 1000)
        }
        refresh()
    }

    /** What is scheduled on shortwave and below, from EiBi: a pick tunes the receiver there. */
    private fun frequencyDirectory(said: TextView, tune: (JSONObject) -> Unit) {
        val f = Form(this)
        val text = f.text(getString(R.string.directory_text), "")
        val now = f.check(getString(R.string.directory_now), true)
        askForm(getString(R.string.frequency_directory), f, R.string.search) {
            val seq = ++askSeq
            Engine.call("frequencies", JSONObject().put("text", text.text.toString().trim()).put("now", now.isChecked).put("seq", seq))
            said.speak(getString(R.string.directory_loading))
            waiting["frequencies"] = { e ->
                val rows = e.optJSONArray("rows")?.objects().orEmpty()
                if (e.optInt("seq") == seq) when {
                    e.has("error") -> said.speak(e.getString("error"))
                    rows.isEmpty() -> said.speak(getString(R.string.directory_none))
                    else -> {
                        val all = e.getInt("count")
                        val title = if (rows.size < all) getString(R.string.directory_first, rows.size, all) else getString(R.string.directory_found, all)
                        choose(title, rows.map { it.getString("label") }) { tune(JSONObject().put("hz", rows[it].getLong("hz")).put("mode", rows[it].getString("mode"))) }
                    }
                }
            }
            Engine.schedule()
        }
    }

    private fun filterList() = askText(getString(R.string.filter), getString(R.string.filter_label)) { text ->
        if (text.isEmpty()) return@askText
        val words = text.lowercase().split(' ').filter { it.isNotEmpty() }
        fun hits(rows: List<Row>) = rows.filter { r -> r is Row.Station && words.all { r.s.optString("name").lowercase().contains(it) } }
        // A level of your lists: the folders in it too.
        val under = cur.place.takeIf { cur.rows.any { it is Row.Lib } }
        val hits = hits(if (under == null) cur.rows else stationsUnder(under))
        push(Screen(Kind.FILTER, getString(R.string.filtered, text)).also {
            it.rows = hits.toMutableList()
            if (under != null) it.refill = { hits(stationsUnder(under)) }
        })
        say(if (hits.isEmpty()) getString(R.string.empty) else count(hits.size))
    }

    private fun withFilters(then: () -> Unit) {
        if (filters != null) return then()
        whenFilters = then
        say(getString(R.string.loading))
        Engine.call("filters"); Engine.schedule()
    }

    private fun searchFilters(): Unit = withFilters {
        val s = stack.lastOrNull { it.kind == Kind.SEARCH } ?: return@withFilters
        val f = filters ?: return@withFilters
        fun pickOne(title: Int, items: List<String>, now: String?, set: (String?) -> Unit) {
            val labels = listOf(getString(R.string.any)) + items
            choose(getString(title), labels, (items.indexOf(now) + 1).coerceAtLeast(0)) { set(if (it == 0) null else items[it - 1]); searchFilters() }
        }
        val sorts = (Engine.call("sorts") as JSONArray).objects()
        commands(getString(R.string.search_filters), listOf(
            "${getString(R.string.genre)}: ${s.genre ?: getString(R.string.any)}" to { pickOne(R.string.genre, f.getJSONArray("genres").strings(), s.genre) { s.genre = it } },
            "${getString(R.string.country)}: ${s.country ?: getString(R.string.any)}" to { pickOne(R.string.country, f.getJSONArray("countries").strings(), s.country) { s.country = it } },
            "${getString(R.string.language)}: ${s.language ?: getString(R.string.any)}" to { pickOne(R.string.language, f.getJSONArray("languages").strings(), s.language) { s.language = it } },
            listOfNotNull(
                "${getString(R.string.sort)}: ${sorts.getOrNull(s.sort)?.getString("name") ?: getString(R.string.default_sort)}",
                getString(R.string.reverse_order).takeIf { s.reverse },
            ).joinToString(", ") to { askSort(s) { searchFilters() } },
            getString(R.string.search_now) to { search() },
        ))
    }

    /** The order of Search or a directory, and whether it is turned around. */
    private fun askSort(s: Screen, done: () -> Unit) {
        val f = Form(this)
        val names = listOf(getString(R.string.default_sort)) + (Engine.call("sorts") as JSONArray).objects().map { it.getString("name") }
        val sort = choice(f, getString(R.string.sort), names, s.sort + 1)
        val reverse = f.check(getString(R.string.reverse_order), s.reverse)
        askForm(getString(R.string.sort), f, android.R.string.ok) {
            s.sort = sort() - 1
            s.reverse = reverse.isChecked
            done()
        }
    }

    private fun browseSort() {
        val s = cur
        askSort(s) {
            stack.removeAt(stack.size - 1)
            openBrowse(s.id, s.title, s.sort, s.reverse)
        }
    }

    private fun volumeDialog() {
        val f = Form(this)
        val v = (Engine.call("volume", JSONObject()) as Number).toInt()
        f.slider(getString(R.string.volume), 0, 200, v, { getString(R.string.percent, it) }) {
            val wasMuted = Engine.call("muted") == true
            Engine.call("volume", JSONObject().put("set", it))
            if (wasMuted) act(getString(R.string.unmuted))
        }
        AlertDialog.Builder(this).setTitle(R.string.volume).setView(f.scroll).setPositiveButton(R.string.close, null).show()
    }

    private fun sleepDialog() {
        val minutes = listOf(0, 15, 30, 45, 60, 90, 120, 180)
        val labels = minutes.map { if (it == 0) getString(R.string.sleep_off) else getString(R.string.minutes_n, it) }
        choose(getString(R.string.sleep), labels) { say(Engine.call("sleep", minutes[it]) as String) }
    }

    private fun equalizer() {
        val eq = Engine.settings.optJSONObject("eq") ?: JSONObject()
        val presets = (Engine.call("presets") as JSONArray).objects()
        val f = Form(this)
        val names = listOf("60 Hz", "170 Hz", "310 Hz", "600 Hz", "1 kHz", "3 kHz", "6 kHz", "12 kHz", "14 kHz", "16 kHz")
        val db = { v: Int -> getString(R.string.db, v) }
        val on = f.check(getString(R.string.eq_on), eq.optBoolean("enabled"))
        val sliders = ArrayList<SeekBar>()
        fun send() { Engine.call("eq", eq); Engine.reloadSettings() }
        on.setOnCheckedChangeListener { _, c -> eq.put("enabled", c); send() }
        val saved = { eq.optJSONArray("saved")?.objects()?.map { it.getString("name") }.orEmpty() }
        val presetName = {
            eq.optString("saved_name").takeIf { it.isNotEmpty() && !eq.isNull("saved_name") }
                ?: presets.firstOrNull { it.getString("id") == eq.optString("preset") }?.getString("name") ?: ""
        }
        val preset = f.button("${getString(R.string.preset)}: ${presetName()}") { b ->
            val names = presets.map { it.getString("name") } + saved().map { getString(R.string.saved_preset, it) }
            choose(getString(R.string.preset), names, presets.indexOfFirst { it.getString("id") == eq.optString("preset") }) { i ->
                if (i < presets.size) Engine.call("set_preset", presets[i].getString("id"))
                else Engine.call("eq_apply_saved", saved()[i - presets.size])
                Engine.reloadSettings()
                val fresh = Engine.settings.getJSONObject("eq")
                fresh.keys().forEach { k -> eq.put(k, fresh.get(k)) }
                on.isChecked = true
                b.text = "${getString(R.string.preset)}: ${presetName()}"
                val bands = eq.getJSONArray("bands")
                sliders.forEachIndexed { j, s -> s.progress = bands.optInt(j) }
            }
        }
        // Read each time: a preset picked here brings its own.
        fun bands() = eq.optJSONArray("bands") ?: JSONArray(List(10) { 0 })
        names.forEachIndexed { i, n ->
            sliders += f.slider(n, -12, 12, bands().optInt(i), db) { v ->
                eq.put("bands", bands().put(i, v)).put("preset", "custom").put("saved_name", JSONObject.NULL).put("enabled", true)
                on.isChecked = true
                send()
                preset.text = "${getString(R.string.preset)}: ${presetName()}"
            }
        }
        f.slider(getString(R.string.preamp), -12, 12, eq.optInt("preamp_db"), db) { v ->
            eq.put("preamp_db", v); eq.put("preamp_enabled", true); send()
        }
        f.button(getString(R.string.save_preset)) {
            askText(getString(R.string.save_preset), getString(R.string.name)) { n ->
                if (n.isEmpty()) return@askText
                Engine.call("eq_save", n)
                Engine.reloadSettings()
                Engine.settings.optJSONObject("eq")?.let { fresh -> fresh.keys().forEach { k -> eq.put(k, fresh.get(k)) } }
                act(getString(R.string.saved))
            }
        }
        f.button(getString(R.string.delete_preset)) {
            val names = saved()
            if (names.isEmpty()) return@button say(getString(R.string.no_saved_presets))
            choose(getString(R.string.delete_preset), names) { i ->
                Engine.call("eq_delete", names[i])
                Engine.reloadSettings()
                Engine.settings.optJSONObject("eq")?.let { fresh -> fresh.keys().forEach { k -> eq.put(k, fresh.get(k)) } }
                act(getString(R.string.deleted))
            }
        }
        AlertDialog.Builder(this).setTitle(R.string.equalizer).setView(f.scroll).setPositiveButton(R.string.close, null).show()
    }

    private fun asset(name: String) = try { assets.open(name).bufferedReader().readText() } catch (_: Exception) { "" }

    /**
     * Menu, Report an issue on GitHub: title and description typed here, then GitHub's new-issue
     * page opens with both filled in and the version line added. GitHub needs the user's own
     * account, so the last step, Create, is theirs in the browser.
     */
    private fun reportIssue() {
        val form = Form(this)
        val summary = form.text(getString(R.string.report_issue_summary), "")
        val details = form.text(getString(R.string.report_issue_details), "",
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE).apply { isSingleLine = false; minLines = 4 }
        val dialog = AlertDialog.Builder(this).setTitle(R.string.report_issue).setView(form.scroll)
            .setPositiveButton(R.string.report_issue_open, null).setNegativeButton(R.string.cancel, null).show()
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val title = summary.text.toString().trim()
            if (title.isEmpty()) { summary.error = getString(R.string.report_issue_summary); summary.requestFocus(); return@setOnClickListener }
            val v = packageManager.getPackageInfo(packageName, 0).versionName
            val body = "${details.text.toString().trim()}\n\n---\nBlindRadio $v on Android ${Build.VERSION.RELEASE} ${Build.MANUFACTURER} ${Build.MODEL}"
            fun enc(s: String) = java.net.URLEncoder.encode(s, "UTF-8").replace("+", "%20")
            openUrl("https://github.com/serrebidev/BlindRadio-Android/issues/new?title=${enc(title)}&body=${enc(body)}")
            dialog.dismiss()
        }
    }

    private fun about() {
        val v = packageManager.getPackageInfo(packageName, 0).versionName
        // Every project link is its own button, so TalkBack and a keyboard
        // reach it, instead of URLs inside the text.
        val form = Form(this)
        form.para(getString(R.string.about_text, v))
        val repo = "https://git.serrebiradio.com/serrebi/BlindRadio-Android"
        for ((label, url) in listOf(
            R.string.about_github to "https://github.com/serrebidev/BlindRadio-Android",
            R.string.about_forgejo to repo,
            R.string.about_projects to "https://projects.serrebiradio.com",
            R.string.about_telegram to "https://t.me/SerrebiProjects",
            R.string.about_credits to "$repo/src/branch/main/CREDITS.md",
        )) form.button(getString(label)) { openUrl(url) }
        AlertDialog.Builder(this).setTitle(R.string.about).setView(form.scroll).setPositiveButton(R.string.close, null).show()
    }

    // ---- import, export ----

    private fun importPlaylist() {
        pickFile(Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), IMPORT)
    }

    private fun importFolder() {
        pickFile(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), IMPORT_FOLDER)
    }

    /** Each top folder of the place as its own playlist file, in a new folder inside the one picked. */
    private fun exportFolder(place: JSONObject) {
        exportFiles = Engine.call("export_folder", place) as JSONObject
        pickFile(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), EXPORT_FOLDER)
    }

    /** Every playlist file under a picked folder, with the subfolders it sits in. Slow on a big folder: off the main thread. */
    private fun readTree(tree: Uri, docId: String, dirs: List<String>, out: JSONArray) {
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, docId)
        val cols = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE)
        contentResolver.query(children, cols, null, null, null)?.use { c ->
            while (c.moveToNext()) {
                val id = c.getString(0)
                val name = c.getString(1) ?: continue
                if (c.getString(2) == Document.MIME_TYPE_DIR) {
                    readTree(tree, id, dirs + name, out)
                } else if (name.substringAfterLast('.', "").lowercase() in PLAYLIST_EXT) {
                    val text = contentResolver.openInputStream(DocumentsContract.buildDocumentUriUsingTree(tree, id))?.use { String(it.readBytes()) } ?: continue
                    out.put(JSONObject().put("dirs", JSONArray(dirs)).put("file", name).put("text", text))
                }
            }
        }
    }

    /** Off the main thread, then back on it: engine calls stay on the main thread. */
    private fun inBackground(work: () -> Unit) {
        Thread {
            try {
                work()
            } catch (e: Exception) {
                runOnUiThread { say(e.message ?: e.toString()) }
            }
        }.start()
    }

    private fun export(place: JSONObject, name: String) = exportAs(Engine.call("export", place) as String, name)

    private fun exportAs(text: String, name: String) {
        exportText = text
        pickFile(
            Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("audio/x-mpegurl").putExtra(Intent.EXTRA_TITLE, "$name.m3u"),
            EXPORT,
        )
    }

    @Deprecated("Framework activity results")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        val uri = data?.data ?: return
        if (resultCode != RESULT_OK) return
        try {
            when (requestCode) {
                EXPORT -> {
                    // Android can end the app while the file picker is open, and the text with it.
                    if (exportText.isEmpty()) return say(getString(R.string.not_saved))
                    // "wt": over a longer file, plain "w" leaves its end.
                    val file = contentResolver.openOutputStream(uri, "wt") ?: throw java.io.IOException(getString(R.string.not_saved))
                    file.use { it.write(exportText.toByteArray()) }
                    act(getString(R.string.exported))
                }
                IMPORT_FOLDER -> {
                    val root = DocumentsContract.getTreeDocumentId(uri)
                    val name = displayName(DocumentsContract.buildDocumentUriUsingTree(uri, root))
                    choose(getString(R.string.import_folder), listOf(getString(R.string.import_as_list, name), getString(R.string.import_into_custom))) { i ->
                        say(getString(R.string.reading_folder))
                        inBackground {
                            val files = JSONArray()
                            readTree(uri, root, emptyList(), files)
                            runOnUiThread {
                                try {
                                    say(Engine.call("import_folder", JSONObject().put("files", files).put("name", name).put("as_list", i == 0)) as String)
                                    reload()
                                } catch (e: Exception) {
                                    say(e.message ?: e.toString())
                                }
                            }
                        }
                    }
                }
                EXPORT_FOLDER -> {
                    val ex = exportFiles ?: return
                    val parent = DocumentsContract.buildDocumentUriUsingTree(uri, DocumentsContract.getTreeDocumentId(uri))
                    inBackground {
                        // The provider names it Jazz (1) when Jazz is taken: nothing is overwritten.
                        val dir = DocumentsContract.createDocument(contentResolver, parent, Document.MIME_TYPE_DIR, ex.getString("name"))
                            ?: throw java.io.IOException(getString(R.string.not_saved))
                        for (f in ex.getJSONArray("files").objects()) {
                            val doc = DocumentsContract.createDocument(contentResolver, dir, "audio/x-mpegurl", f.getString("name"))
                                ?: throw java.io.IOException(getString(R.string.not_saved))
                            contentResolver.openOutputStream(doc)?.use { it.write(f.getString("text").toByteArray()) }
                        }
                        runOnUiThread { act(getString(R.string.exported)) }
                    }
                }
                IMPORT -> {
                    val text = contentResolver.openInputStream(uri)?.use { it.readBytes() }?.let { String(it) } ?: return
                    val name = displayName(uri).substringBeforeLast('.').ifEmpty { getString(R.string.imported) }
                    choose(getString(R.string.import_playlist), listOf(getString(R.string.import_as_list, name), getString(R.string.import_into_custom))) { i ->
                        say(Engine.call("import", JSONObject().put("text", text).put("name", name).put("as_list", i == 0)) as String)
                        reload()
                    }
                }
            }
        } catch (e: Exception) {
            say(e.message ?: e.toString())
        }
    }

    private fun displayName(uri: Uri): String =
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        } ?: getString(R.string.imported)

    // ---- row and context menus ----

    private val actionIds = intArrayOf(
        R.id.act_0, R.id.act_1, R.id.act_2, R.id.act_3, R.id.act_4, R.id.act_5, R.id.act_6, R.id.act_7,
        R.id.act_8, R.id.act_9, R.id.act_10, R.id.act_11, R.id.act_12, R.id.act_13, R.id.act_14, R.id.act_15,
        R.id.act_16, R.id.act_17, R.id.act_18, R.id.act_19,
    )

    override fun onCreateContextMenu(menu: ContextMenu, v: View, info: ContextMenu.ContextMenuInfo?) {
        val pos = (info as? AdapterView.AdapterContextMenuInfo)?.position ?: return
        actions(pos).forEachIndexed { i, (label, _) -> menu.add(0, i, i, label) }
        cur.rows.getOrNull(pos)?.let { menu.setHeaderTitle(label(it)) }
    }

    override fun onContextItemSelected(item: MenuItem): Boolean {
        val pos = (item.menuInfo as? AdapterView.AdapterContextMenuInfo)?.position ?: return false
        attempt(actions(pos).getOrNull(item.itemId)?.second ?: return false)
        return true
    }

    /** The now-playing line: click plays or pauses, the player's commands are its TalkBack actions. */
    inner class NowView(context: Context) : TextView(context) {
        override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(info)
            if (!Engine.started) return
            info.addAction(AccessibilityAction(AccessibilityNodeInfo.ACTION_CLICK, getString(if (Engine.sounding) R.string.pause else R.string.play)))
            playerCommands().take(actionIds.size).forEachIndexed { i, (label, _) -> info.addAction(AccessibilityAction(actionIds[i], label)) }
        }

        override fun performAccessibilityAction(action: Int, arguments: Bundle?): Boolean {
            val i = actionIds.indexOf(action)
            if (i >= 0 && Engine.started) {
                attempt(playerCommands().getOrNull(i)?.second ?: return false)
                return true
            }
            return super.performAccessibilityAction(action, arguments)
        }
    }

    /** A row: its text, its state, its click label, and its TalkBack actions. */
    inner class RowView(context: Context) : TextView(context) {
        var pos = -1

        init {
            val pad = dp(12)
            setPadding(pad, pad, pad, pad)
            textSize = 18f
            // Large enough to touch, per the minimum target size.
            minHeight = dp(48)
        }

        override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(info)
            val r = cur.rows.getOrNull(pos) ?: return
            val click = when (r) {
                is Row.Station -> getString(if (isPlaying(r.s) && !Engine.paused) R.string.pause else R.string.play)
                is Row.Folder, is Row.Lib -> getString(R.string.open)
                is Row.More -> getString(R.string.load_more)
                is Row.Item -> getString(R.string.turn_on_off)
            }
            info.addAction(AccessibilityAction(AccessibilityNodeInfo.ACTION_CLICK, click))
            actions(pos).take(actionIds.size).forEachIndexed { i, (label, _) ->
                info.addAction(AccessibilityAction(actionIds[i], label))
            }
        }

        override fun performAccessibilityAction(action: Int, arguments: Bundle?): Boolean {
            val i = actionIds.indexOf(action)
            if (i >= 0) {
                attempt(actions(pos).getOrNull(i)?.second ?: return false)
                return true
            }
            val done = super.performAccessibilityAction(action, arguments)
            // A swipe or a touch put TalkBack here: tune, like an arrow key would.
            if (action == AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS) landed(pos)
            return done
        }
    }

    inner class RowAdapter : BaseAdapter() {
        override fun getCount() = if (stack.isEmpty()) 0 else cur.rows.size
        override fun getItem(pos: Int) = cur.rows[pos]
        override fun getItemId(pos: Int) = pos.toLong()

        override fun getView(pos: Int, convert: View?, parent: ViewGroup): View {
            val v = convert as? RowView ?: RowView(parent.context)
            v.pos = pos
            v.contentDescription = null
            v.state(null)
            when (val r = cur.rows[pos]) {
                is Row.Station -> {
                    val text = SpannableStringBuilder(r.s.optString("name"))
                    val info = r.s.optString("info")
                    if (info.isNotEmpty()) {
                        val start = text.length
                        text.append('\n').append(info)
                        text.setSpan(RelativeSizeSpan(0.8f), start, text.length, 0)
                    }
                    v.text = text
                    if (isPlaying(r.s)) {
                        if (Build.VERSION.SDK_INT >= 30) v.state(getString(R.string.playing))
                        else v.contentDescription = "$text, ${getString(R.string.playing)}"
                    }
                }
                is Row.Folder -> v.text = r.name
                is Row.Lib -> v.text = getString(if (r.isList) R.string.list_row else R.string.folder_row, r.name, count(r.count))
                is Row.More -> v.text = getString(R.string.load_more)
                is Row.Item -> v.text = r.text
            }
            return v
        }
    }
}
