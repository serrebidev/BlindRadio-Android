package dev.serrebi.blindradio

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.net.wifi.WifiManager
import android.os.IBinder
import android.os.PowerManager

/**
 * Keeps the process and the network awake while a station plays, and gives the
 * system a media session: remote and headset play/pause, the TV's now-playing card.
 * The engine itself lives in [Engine]; this only follows it.
 */
class PlaybackService : Service() {
    companion object {
        var instance: PlaybackService? = null
            private set
        private const val CHANNEL = "playback"
        private const val ID = 1
        private const val ACTION_STOP = "dev.serrebi.blindradio.STOP"
    }

    private lateinit var session: MediaSession
    private lateinit var audio: AudioManager
    private var focus: AudioFocusRequest? = null
    /** Focus is asked for only once something plays: a scheduled recording is silent. */
    private var focused = false
    private val created = android.os.SystemClock.uptimeMillis()
    private var wake: PowerManager.WakeLock? = null
    private var wifi: WifiManager.WifiLock? = null
    /** Lost to a call or another app for a moment: play again when it gives focus back. */
    private var resume = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        instance = this
        audio = getSystemService(AudioManager::class.java)
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.channel), NotificationManager.IMPORTANCE_LOW),
        )
        session = MediaSession(this, "BlindRadio").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() { Engine.play() }
                override fun onPause() { Engine.pause() }
                override fun onStop() { Engine.stop() }
            })
            isActive = true
        }
        // Held as long as a station plays, however long that is; released in onDestroy.
        @SuppressLint("WakelockTimeout")
        wake = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "BlindRadio:play").apply { acquire() }
        wifi = getSystemService(WifiManager::class.java)
            .createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, "BlindRadio:play").apply { acquire() }
        val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build(),
            )
            .setOnAudioFocusChangeListener { change ->
                when (change) {
                    // Gone for good: the next play asks for it again.
                    AudioManager.AUDIOFOCUS_LOSS -> { resume = false; focused = false; Engine.stop() }
                    // Paused, not stopped: a call must not end a recording.
                    AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                        resume = Engine.sounding
                        Engine.pause()
                    }
                    AudioManager.AUDIOFOCUS_GAIN -> if (resume) { resume = false; Engine.play() }
                }
            }
            .build()
        focus = request
        registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
    }

    /** Headphones pulled out or gone: do not go on aloud through the speaker. */
    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(ctx: Context, intent: Intent) { resume = false; Engine.pause() }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        Engine.schedule()
        if (intent?.action == ACTION_STOP) {
            resume = false
            // With nothing playing, what runs is a recording in the background.
            if (Engine.playing == null && Engine.recording) Engine.run("record") else Engine.stop()
        }
        startForeground(ID, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        update()
        return START_NOT_STICKY
    }

    private fun notification(): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val stop = PendingIntent.getService(
            this, 1, Intent(this, PlaybackService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_radio)
            .setContentTitle(Engine.playing?.optString("name") ?: getString(if (Engine.recording) R.string.recording else R.string.app_name))
            .setContentText(Engine.line)
            .setContentIntent(open)
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, getString(R.string.stop), stop).build())
            .setStyle(Notification.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0))
            .build()
    }

    /** Follows the engine: new station or title, or stopped (then the service ends). */
    fun update() {
        val st = Engine.playing
        if (st != null && !focused) focus?.let { focused = audio.requestAudioFocus(it) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED }
        // Only a recording is left: other apps may have the sound.
        if (st == null && !resume && focused) focus?.let { audio.abandonAudioFocusRequest(it); focused = false }
        if (st == null && !resume && !Engine.busy) {
            // Woken by a schedule's alarm: give the engine's first checks time to start it.
            val age = android.os.SystemClock.uptimeMillis() - created
            if (age < 5000) {
                android.os.Handler(mainLooper).postDelayed({ instance?.update() }, 5000 - age)
                return
            }
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return
        }
        session.setPlaybackState(
            PlaybackState.Builder()
                .setActions(
                    PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
                        PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_STOP,
                )
                .setState(
                    if (Engine.sounding) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
                    PlaybackState.PLAYBACK_POSITION_UNKNOWN, 1f,
                )
                .build(),
        )
        session.setMetadata(
            MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, st?.optString("name") ?: "")
                .putString(MediaMetadata.METADATA_KEY_ARTIST, Engine.line)
                .build(),
        )
        getSystemService(NotificationManager::class.java).notify(ID, notification())
    }

    override fun onDestroy() {
        instance = null
        // Polling can stop with us, less than a minute after an alarm: arm the next one now.
        Alarms.sync(this)
        unregisterReceiver(unplugged)
        focus?.let { audio.abandonAudioFocusRequest(it) }
        session.release()
        wake?.takeIf { it.isHeld }?.release()
        wifi?.takeIf { it.isHeld }?.release()
        super.onDestroy()
    }
}
