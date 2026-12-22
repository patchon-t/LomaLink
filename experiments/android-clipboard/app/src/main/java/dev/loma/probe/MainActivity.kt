package dev.loma.probe

import android.Manifest
import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.PersistableBundle
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

class MainActivity : Activity() {
    private val probe by lazy { Probe.get(this) }
    private lateinit var output: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(32, 32, 32, 32)
        }
        fun button(label: String, action: () -> Unit) =
            column.addView(Button(this).apply { text = label; setOnClickListener { action() } })

        button("1. เชื่อม Shizuku") { probe.connect(ask = true) }
        button("2. เขียนแล้วอ่านกลับ") { probe.roundTrip("ทดสอบหน้าแอป") }
        button("3. เริ่มเฝ้าเบื้องหลัง") { WatchService.start(this) }
        button("4. เขียนเบื้องหลังใน 10 วินาที") { probe.roundTrip("ทดสอบเบื้องหลัง", delaySeconds = 10) }
        button("5. ก๊อปข้อความลับจำลอง") { copySensitive() }
        button("หยุดเฝ้า") { WatchService.stop(this) }
        button("แชร์รายงาน") { share() }
        button("ล้างรายงาน") { probe.report.clear() }
        output = TextView(this).apply { textSize = 12f; setTextIsSelectable(true) }
        column.addView(output)
        setContentView(ScrollView(this).apply { fitsSystemWindows = true; addView(column) })

        if (Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
    }

    override fun onStart() {
        super.onStart()
        probe.report.appVisible = true
        probe.report.onChange = { runOnUiThread(::refresh) }
        refresh()
    }

    override fun onStop() {
        probe.report.appVisible = false
        probe.report.onChange = null
        super.onStop()
    }

    private fun refresh() {
        val newestFirst = probe.report.text().trimEnd().lines().takeLast(200).reversed()
        output.text = "${probe.report.header()}\n\n${newestFirst.joinToString("\n")}"
    }

    private fun copySensitive() {
        val clip = ClipData.newPlainText("loma-probe", "not-a-real-secret")
        clip.description.extras = PersistableBundle().apply {
            putBoolean("android.content.extra.IS_SENSITIVE", true)
        }
        getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
        probe.report.add("ก๊อปข้อความลับจำลองแล้ว")
    }

    private fun share() {
        val send = Intent(Intent.ACTION_SEND).setType("text/plain")
            .putExtra(Intent.EXTRA_TEXT, "${probe.report.header()}\n\n${probe.report.text()}")
        startActivity(Intent.createChooser(send, "แชร์รายงาน"))
    }
}
