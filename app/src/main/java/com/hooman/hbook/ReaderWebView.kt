package com.hooman.hbook

import android.content.Context
import android.graphics.Rect
import android.view.ActionMode
import android.view.Menu
import android.view.MenuItem
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.webkit.WebView
import kotlin.math.abs

/** Actions in the compact floating selection toolbar. */
enum class SelectionAction {
    HIGHLIGHT,
    NOTE,
    QUOTE,
    COPY,
}

/**
 * WebView with reader gestures and a compact floating selection action mode.
 *
 * Long-press text selection stays native; page swipes are only claimed after a
 * deliberate horizontal drag, so selection handles and scrolling still work.
 */
class ReaderWebView(context: Context) : WebView(context) {

    interface Host {
        fun readerMode(): ReaderMode
        fun isReaderActive(): Boolean
        fun hasSelection(): Boolean
        fun selectionContainsPoint(x: Float, y: Float): Boolean
        fun clearSelectionFromOutsideTap()
        fun suppressNextTap()
        fun toggleChrome()
        fun turnPage(forward: Boolean)
        fun onSelectionAction(action: SelectionAction)
        fun selectionContentRect(outRect: Rect): Boolean
    }

    var host: Host? = null

    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
    private val longPressTimeout = ViewConfiguration.getLongPressTimeout().toLong()
    private var downX = 0f
    private var downY = 0f
    private var downTime = 0L
    private var selectionAtDown = false
    private var moved = false
    private var longPressReached = false
    private var gestureClaimed = false
    private var swipeForward = false
    private var selectionMode: ActionMode? = null

    override fun startActionMode(callback: ActionMode.Callback?): ActionMode? {
        val h = host
        if (h == null || !h.isReaderActive()) return super.startActionMode(callback)
        return startSelectionMode(callback)
    }

    override fun startActionMode(callback: ActionMode.Callback?, type: Int): ActionMode? {
        val h = host
        if (h == null || !h.isReaderActive()) return super.startActionMode(callback, type)
        return startSelectionMode(callback)
    }

    private fun startSelectionMode(callback: ActionMode.Callback?): ActionMode? {
        val wrapped = SelectionActionModeCallback(callback)
        val mode = super.startActionMode(wrapped, ActionMode.TYPE_FLOATING)
            ?: super.startActionMode(wrapped)
        selectionMode = mode
        return mode
    }

    fun finishSelectionActionMode() {
        val mode = selectionMode
        selectionMode = null
        mode?.finish()
    }

    /** Recompute the floating toolbar anchor after the selection rect changes. */
    fun invalidateSelectionRect() {
        selectionMode?.invalidateContentRect()
    }

    private inner class SelectionActionModeCallback(
        private val original: ActionMode.Callback?,
    ) : ActionMode.Callback2() {

        override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
            val created = original?.onCreateActionMode(mode, menu) ?: true
            if (!created) return false
            pruneConflictingSystemItems(menu)
            addSelectionItems(menu)
            selectionMode = mode
            return true
        }

        override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean {
            original?.onPrepareActionMode(mode, menu)
            pruneConflictingSystemItems(menu)
            addSelectionItems(menu)
            return true
        }

        override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
            val action = when (item.itemId) {
                MENU_HIGHLIGHT -> SelectionAction.HIGHLIGHT
                MENU_NOTE -> SelectionAction.NOTE
                MENU_QUOTE -> SelectionAction.QUOTE
                MENU_COPY -> SelectionAction.COPY
                else -> null
            }
            if (action != null) {
                host?.onSelectionAction(action)
                return true
            }
            return original?.onActionItemClicked(mode, item) ?: false
        }

        override fun onDestroyActionMode(mode: ActionMode) {
            original?.onDestroyActionMode(mode)
            if (selectionMode === mode) selectionMode = null
        }

        override fun onGetContentRect(mode: ActionMode, view: View, outRect: Rect) {
            if (host?.selectionContentRect(outRect) == true) return
            val orig = original
            if (orig is ActionMode.Callback2) {
                orig.onGetContentRect(mode, view, outRect)
                if (!outRect.isEmpty) return
            }
            val cx = view.width / 2
            val cy = (view.height / 3).coerceAtLeast(1)
            outRect.set(cx, cy, cx, cy)
        }
    }

    /**
     * WebView adds its own Copy/Share/Select-all items. They duplicate or
     * overflow our compact four-action toolbar, so only those known system
     * selection actions are removed before our items are added.
     */
    private fun pruneConflictingSystemItems(menu: Menu) {
        val systemIds = setOf(
            android.R.id.copy,
            android.R.id.cut,
            android.R.id.paste,
            android.R.id.selectAll,
            android.R.id.shareText,
        )
        for (i in menu.size() - 1 downTo 0) {
            val item = menu.getItem(i)
            val id = item.itemId
            if (id in CUSTOM_IDS) continue
            val title = item.title?.toString()?.trim()?.lowercase().orEmpty()
            val conflicts = id in systemIds || title == "copy" || title == "share" ||
                title == "select all"
            if (conflicts) menu.removeItem(id)
        }
    }

    private fun addSelectionItems(menu: Menu) {
        val items = listOf(
            MENU_HIGHLIGHT to "Highlight",
            MENU_NOTE to "Note",
            MENU_QUOTE to "Quote",
            MENU_COPY to "Copy",
        )
        items.forEachIndexed { index, (id, label) ->
            val item = menu.findItem(id) ?: menu.add(Menu.NONE, id, index, label)
            item.setShowAsAction(MenuItem.SHOW_AS_ACTION_ALWAYS)
        }
    }

    override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
        val h = host
        if (h == null || !h.isReaderActive()) return super.dispatchTouchEvent(ev)
        val mode = h.readerMode()
        when (ev.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = ev.x
                downY = ev.y
                downTime = ev.eventTime
                selectionAtDown = h.hasSelection() || selectionMode != null
                moved = false
                longPressReached = false
                gestureClaimed = false
            }
            MotionEvent.ACTION_MOVE -> {
                if (gestureClaimed) return true
                val dx = ev.x - downX
                val dy = ev.y - downY
                if (dx * dx + dy * dy > touchSlop * touchSlop) moved = true
                if (ev.eventTime - downTime >= longPressTimeout) longPressReached = true
                if (mode.paged && !longPressReached && !selectionAtDown && selectionMode == null &&
                    abs(dx) > touchSlop && abs(dx) > abs(dy) * 1.25f
                ) {
                    gestureClaimed = true
                    swipeForward = if (mode.rtl) dx > 0f else dx < 0f
                    cancelWebGesture(ev)
                    return true
                }
            }
            MotionEvent.ACTION_UP -> {
                if (gestureClaimed) {
                    if (!longPressReached && !selectionAtDown) h.turnPage(swipeForward)
                    gestureClaimed = false
                    return true
                }
                val elapsed = ev.eventTime - downTime
                if (elapsed >= longPressTimeout) longPressReached = true
                if (longPressReached) {
                    // A long press may open native selection; its release must
                    // never be mistaken for a chrome or edge page-turn tap.
                    h.suppressNextTap()
                }
                val isTap = !moved && !longPressReached && elapsed <= longPressTimeout
                if (isTap && selectionAtDown) {
                    if (!h.selectionContainsPoint(ev.x, ev.y)) {
                        cancelWebGesture(ev)
                        h.clearSelectionFromOutsideTap()
                        return true
                    }
                    // Tapping inside a selection keeps the selection, but must
                    // never be treated as a page-turn tap.
                    h.suppressNextTap()
                }
            }
            MotionEvent.ACTION_CANCEL -> {
                gestureClaimed = false
            }
        }
        return super.dispatchTouchEvent(ev)
    }

    private fun cancelWebGesture(ev: MotionEvent) {
        val cancel = MotionEvent.obtain(ev)
        cancel.action = MotionEvent.ACTION_CANCEL
        super.dispatchTouchEvent(cancel)
        cancel.recycle()
    }

    private companion object {
        const val MENU_HIGHLIGHT = Menu.FIRST + 410
        const val MENU_NOTE = Menu.FIRST + 411
        const val MENU_QUOTE = Menu.FIRST + 412
        const val MENU_COPY = Menu.FIRST + 413
        val CUSTOM_IDS = setOf(MENU_HIGHLIGHT, MENU_NOTE, MENU_QUOTE, MENU_COPY)
    }
}
