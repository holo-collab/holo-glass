package dev.hologlass.demo

import android.app.Activity
import android.content.res.Configuration
import android.graphics.Color
import android.hardware.display.DisplayManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.util.Log
import android.view.Choreographer
import android.view.Gravity
import android.view.MotionEvent
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout

/**
 * The thin Android shell of the Holo Glass demo. It holds the drawing surface, passes touches,
 * the system's insets, light or dark and Reduce motion to the Rust side, asks for a frame only
 * when the Rust side says something moves, and lays the phone's two typing lines over the
 * fields the Rust side draws. It has no network, no services and no permissions.
 * The keyboard bridge (the two EditTexts and their two show functions) is Holo Manga's, copied.
 */
class MainActivity : Activity() {
    companion object {
        init {
            System.loadLibrary("hologlassdemo")
        }
    }

    private val main = Handler(Looper.getMainLooper())
    private lateinit var inlineSearch: EditText
    private lateinit var promptInput: EditText
    private var suppressPromptCallback = false
    private var promptVisible = false
    private var suppressSearchCallback = false
    private var vsyncPosted = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The picture runs under the status and navigation bars; the Rust side keeps clear of them.
        if (Build.VERSION.SDK_INT >= 30) window.setDecorFitsSystemWindows(false)
        val density = resources.displayMetrics.density

        val root = FrameLayout(this).apply {
            setBackgroundColor(Color.parseColor("#0C0C0C"))
            setOnApplyWindowInsetsListener { v, insets ->
                if (Build.VERSION.SDK_INT >= 30) {
                    val i = insets.getInsets(
                        android.view.WindowInsets.Type.systemBars()
                            or android.view.WindowInsets.Type.displayCutout()
                    )
                    nativeInsets(i.top, i.bottom)
                    // How wide the system's own gesture strip (Back) is at each side edge.
                    val g = insets.getInsets(android.view.WindowInsets.Type.systemGestures())
                    val cap = resources.displayMetrics.widthPixels / 3
                    nativeGestureInsets(g.left.coerceIn(0, cap), g.right.coerceIn(0, cap))
                    // The keyboard's height (0 when it is down): the question box stays above it.
                    nativeKeyboard(insets.getInsets(android.view.WindowInsets.Type.ime()).bottom)
                } else {
                    @Suppress("DEPRECATION")
                    nativeInsets(insets.stableInsetTop, insets.stableInsetBottom)
                }
                v.onApplyWindowInsets(insets)
            }
        }

        val surfaceView = object : SurfaceView(this) {
            override fun onTouchEvent(ev: MotionEvent): Boolean {
                when (ev.actionMasked) {
                    MotionEvent.ACTION_DOWN -> nativeTouch(0, ev.x, ev.y)
                    MotionEvent.ACTION_MOVE -> nativeTouch(1, ev.x, ev.y)
                    MotionEvent.ACTION_UP -> nativeTouchUp(ev.x, ev.y)
                    // The system took the touch away (its Back swipe, Home): nothing is done.
                    MotionEvent.ACTION_CANCEL -> nativeTouch(3, ev.x, ev.y)
                    else -> return super.onTouchEvent(ev)
                }
                return true
            }
        }
        surfaceView.holder.addCallback(object : SurfaceHolder.Callback {
            override fun surfaceCreated(holder: SurfaceHolder) {
                nativeSurfaceReady(holder.surface)
            }
            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                nativeSurfaceReady(holder.surface)
            }
            override fun surfaceDestroyed(holder: SurfaceHolder) {
                nativeSurfaceDestroyed()
            }
        })
        root.addView(
            surfaceView,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )

        // The inline search line, laid over the search field the app draws.
        inlineSearch = EditText(this).apply {
            visibility = View.GONE
            setSingleLine(true)
            setTextColor(Color.parseColor("#F5F5F5"))
            setHintTextColor(Color.parseColor("#7A7A7A"))
            textSize = 16f
            background = null
            imeOptions = EditorInfo.IME_ACTION_SEARCH or EditorInfo.IME_FLAG_NO_EXTRACT_UI
            setPadding((4 * density).toInt(), 0, (4 * density).toInt(), 0)
            gravity = Gravity.CENTER_VERTICAL
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                override fun afterTextChanged(s: Editable?) {
                    if (!suppressSearchCallback) {
                        nativeInlineSearchChanged(s?.toString() ?: "")
                    }
                }
            })
            setOnEditorActionListener { _, actionId, _ ->
                if (actionId == EditorInfo.IME_ACTION_SEARCH || actionId == EditorInfo.IME_ACTION_DONE) {
                    val q = text?.toString() ?: ""
                    val imm = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager
                    imm?.hideSoftInputFromWindow(windowToken, 0)
                    nativeInlineSearchSubmit(q)
                    true
                } else {
                    false
                }
            }
        }
        root.addView(inlineSearch, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, (46 * density).toInt()))

        // The app draws its question box itself; this line sits exactly on its field so the
        // phone's keyboard has something real to type into. It has no background of its own.
        promptInput = EditText(this).apply {
            visibility = View.GONE
            setSingleLine(true)
            textSize = 16f
            background = null
            gravity = Gravity.CENTER_VERTICAL
            setPadding((16 * density).toInt(), 0, (16 * density).toInt(), 0)
            imeOptions = EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                override fun afterTextChanged(s: Editable?) {
                    if (!suppressPromptCallback) nativePromptText(s?.toString() ?: "")
                }
            })
            setOnEditorActionListener { _, actionId, event ->
                val enter = event != null && event.keyCode == android.view.KeyEvent.KEYCODE_ENTER &&
                    event.action == android.view.KeyEvent.ACTION_DOWN
                if (actionId == EditorInfo.IME_ACTION_DONE || enter) {
                    nativePromptDone()
                    true
                } else {
                    false
                }
            }
        }
        root.addView(promptInput, FrameLayout.LayoutParams(0, 0))
        setContentView(root)

        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT
            ) { nativeBack() }
        }

        nativeInit(this, density)
        sendSystemLook(resources.configuration)
        sendReduceMotion()
    }

    override fun onResume() {
        super.onResume()
        // "Remove animations" can change while the app is away.
        sendReduceMotion()
        askForTopRefreshRate()
        (getSystemService(DISPLAY_SERVICE) as? DisplayManager)?.registerDisplayListener(displayListener, main)
    }

    override fun onPause() {
        super.onPause()
        (getSystemService(DISPLAY_SERVICE) as? DisplayManager)?.unregisterDisplayListener(displayListener)
    }

    private val displayListener = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(displayId: Int) {}
        override fun onDisplayRemoved(displayId: Int) {}
        override fun onDisplayChanged(displayId: Int) = askForTopRefreshRate()
    }

    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        nativeBack()
    }

    override fun onDestroy() {
        nativeSurfaceDestroyed()
        super.onDestroy()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        sendSystemLook(newConfig)
    }

    /**
     * The drawing thread asks for the next refresh's frame time while something moves; the answer
     * is the display's own time for that frame, which steps every spring evenly. One request at a
     * time, and nothing is asked for at rest.
     */
    fun onRequestVsync() {
        main.post { postVsync() }
    }

    private fun postVsync() {
        if (vsyncPosted) return
        vsyncPosted = true
        Choreographer.getInstance().postFrameCallback { ns ->
            vsyncPosted = false
            // The chain goes on only while the drawing side says something moves.
            if (nativeVsync(ns)) postVsync()
        }
    }

    /** Asks for the fastest refresh rate at the size the screen has now, and tells the Rust side. */
    private fun askForTopRefreshRate() {
        try {
            @Suppress("DEPRECATION")
            val d = windowManager.defaultDisplay ?: return
            val cur = d.mode
            val all = d.supportedModes.map { ScreenMode(it.modeId, it.physicalWidth, it.physicalHeight, it.refreshRate) }
            val now = ScreenMode(cur.modeId, cur.physicalWidth, cur.physicalHeight, cur.refreshRate)
            val best = DisplayModes.fastest(now, all)
            val lp = window.attributes
            if (lp.preferredDisplayModeId != best.id) {
                lp.preferredDisplayModeId = best.id
                window.attributes = lp
            }
            nativeDisplayRate(best.hz)
        } catch (e: Exception) {
            Log.w("hologlass", "refresh rate request failed", e)
        }
    }

    private fun sendReduceMotion() {
        val off = android.provider.Settings.Global.getFloat(contentResolver, android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f ||
            android.provider.Settings.Global.getFloat(contentResolver, android.provider.Settings.Global.TRANSITION_ANIMATION_SCALE, 1f) == 0f
        nativeSetReduceMotion(off)
    }

    /** Tells the app whether the phone is in dark mode. */
    private fun sendSystemLook(c: Configuration) {
        val dark = (c.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
        nativeSetSystemLook(dark)
    }

    /** The typing box's text, hint and cursor colours follow the drawn look (0xRRGGBB each). */
    fun onSetSearchInk(text: Int, hint: Int) {
        main.post {
            val t = 0xFF000000.toInt() or text
            inlineSearch.setTextColor(t)
            inlineSearch.setHintTextColor(0xFF000000.toInt() or hint)
            if (Build.VERSION.SDK_INT >= 29) {
                inlineSearch.textCursorDrawable?.setTint(t)
            }
            inlineSearch.highlightColor = (0x55000000 or (text and 0xFFFFFF))
        }
    }

    /** Dark icons on the status and navigation bars while the app draws a light look; light icons otherwise. */
    fun onSetSystemBars(dark: Boolean) {
        main.post {
            if (Build.VERSION.SDK_INT >= 30) {
                val m = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                    android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                window.insetsController?.setSystemBarsAppearance(if (dark) 0 else m, m)
            } else {
                @Suppress("DEPRECATION")
                var f = window.decorView.systemUiVisibility
                var bits = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
                if (Build.VERSION.SDK_INT >= 26) bits = bits or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
                f = if (dark) f and bits.inv() else f or bits
                @Suppress("DEPRECATION")
                window.decorView.systemUiVisibility = f
            }
        }
    }

    /**
     * The app's question box moved, opened or closed: lay the typing line over its field
     * (pixels). [cls] is the keyboard: 0 text, 1 web address, 2 text without suggestions,
     * 3 hidden. [reset] empties the line to [initial] (a new question); otherwise the letters
     * are left alone. [focus] raises the keyboard into it.
     */
    fun onShowPromptInput(
        show: Boolean,
        focus: Boolean,
        reset: Boolean,
        cls: Int,
        initial: String,
        hint: String,
        x: Int,
        y: Int,
        w: Int,
        h: Int,
        textInk: Int,
        hintInk: Int,
    ) {
        main.post {
            val imm = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager
            if (!show) {
                promptVisible = false
                imm?.hideSoftInputFromWindow(promptInput.windowToken, 0)
                promptInput.clearFocus()
                suppressPromptCallback = true
                promptInput.setText("")
                suppressPromptCallback = false
                promptInput.visibility = View.GONE
                return@post
            }
            val lp = promptInput.layoutParams as FrameLayout.LayoutParams
            lp.width = w
            lp.height = h
            lp.leftMargin = x
            lp.topMargin = y
            promptInput.layoutParams = lp
            val t = 0xFF000000.toInt() or textInk
            promptInput.setTextColor(t)
            promptInput.setHintTextColor(0xFF000000.toInt() or hintInk)
            promptInput.highlightColor = 0x55000000 or (textInk and 0xFFFFFF)
            if (Build.VERSION.SDK_INT >= 29) {
                promptInput.textCursorDrawable?.setTint(t)
            }
            if (reset || !promptVisible) {
                promptInput.hint = hint
                // The type is set before the letters: changing it keeps what is typed, so it is
                // emptied first and the question's own start put in.
                val kind = when (cls) {
                    1 -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
                    2 -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                    3 -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
                    else -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                }
                promptInput.inputType = kind
                promptInput.imeOptions = EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI or
                    (if (cls == 3) EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING else 0)
                // setInputType on a single line resets the transformation method: set it again.
                promptInput.setSingleLine(true)
                promptInput.transformationMethod = if (cls == 3) {
                    android.text.method.PasswordTransformationMethod.getInstance()
                } else {
                    null
                }
                suppressPromptCallback = true
                promptInput.setText(initial)
                promptInput.setSelection(initial.length)
                suppressPromptCallback = false
                imm?.restartInput(promptInput)
            }
            promptVisible = true
            promptInput.visibility = View.VISIBLE
            if (focus) {
                promptInput.requestFocus()
                imm?.showSoftInput(promptInput, InputMethodManager.SHOW_IMPLICIT)
            }
        }
    }

    fun onShowInlineSearch(
        show: Boolean,
        focus: Boolean,
        initial: String,
        hint: String,
        topPx: Int,
        heightPx: Int,
        leftPx: Int,
        rightPx: Int,
    ) {
        main.post {
            val imm = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager
            if (show) {
                val lp = inlineSearch.layoutParams as FrameLayout.LayoutParams
                lp.topMargin = topPx
                lp.height = heightPx
                lp.leftMargin = leftPx
                lp.rightMargin = rightPx
                inlineSearch.layoutParams = lp
                inlineSearch.hint = hint
                suppressSearchCallback = true
                if (inlineSearch.text.toString() != initial) {
                    inlineSearch.setText(initial)
                    inlineSearch.setSelection(initial.length)
                }
                suppressSearchCallback = false
                inlineSearch.visibility = View.VISIBLE
                if (focus) {
                    inlineSearch.requestFocus()
                    imm?.showSoftInput(inlineSearch, InputMethodManager.SHOW_IMPLICIT)
                } else {
                    // The box stays to show the search; only the keyboard goes.
                    imm?.hideSoftInputFromWindow(inlineSearch.windowToken, 0)
                    inlineSearch.clearFocus()
                }
            } else {
                imm?.hideSoftInputFromWindow(inlineSearch.windowToken, 0)
                inlineSearch.clearFocus()
                inlineSearch.visibility = View.GONE
            }
        }
    }

    private external fun nativeInit(activity: MainActivity, density: Float)
    private external fun nativeSurfaceReady(surface: Surface)
    private external fun nativeSurfaceDestroyed()
    private external fun nativeInsets(top: Int, bottom: Int)
    private external fun nativeGestureInsets(left: Int, right: Int)
    private external fun nativeDisplayRate(hz: Float)
    private external fun nativeVsync(frameTimeNanos: Long): Boolean
    private external fun nativeTouch(kind: Int, x: Float, y: Float)
    private external fun nativeTouchUp(x: Float, y: Float)
    private external fun nativeBack()
    private external fun nativeSetSystemLook(dark: Boolean)
    private external fun nativeSetReduceMotion(on: Boolean)
    private external fun nativeKeyboard(height: Int)
    private external fun nativePromptText(text: String)
    private external fun nativePromptDone()
    private external fun nativeInlineSearchChanged(text: String)
    private external fun nativeInlineSearchSubmit(text: String)
}
