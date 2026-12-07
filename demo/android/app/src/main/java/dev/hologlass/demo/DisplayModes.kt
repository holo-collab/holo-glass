package dev.hologlass.demo

/** One way the screen can run: its picture size and how often it refreshes. */
data class ScreenMode(val id: Int, val width: Int, val height: Int, val hz: Float)

object DisplayModes {
    /**
     * The mode the app should ask for: the fastest one at the size the screen runs now. A mode at
     * another size is never picked (switching size flashes the screen), and the one running
     * now wins a tie, so nothing changes when it is already the fastest.
     */
    fun fastest(current: ScreenMode, all: List<ScreenMode>): ScreenMode {
        var best = current
        for (m in all) {
            if (m.width != current.width || m.height != current.height) continue
            if (m.hz > best.hz + 0.5f) best = m
        }
        return best
    }
}
