package dev.kofler.zenosyne.widget

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.DashPathEffect
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextUtils
import kotlin.math.ceil
import kotlin.math.roundToInt
import kotlin.math.max
import kotlin.math.min

/** Keep in sync with the row dimensions in day_widget.xml. */
internal const val HOUR_HEIGHT_DP = 60f
internal const val ALL_DAY_ROW_DP = 41f

/** An item's icons, as in `zenosyne_core::marks`: their side, the space
 * between two, below them, and kept above them clear of the text. */
private const val MARK_DP = 12f
private const val MARK_GAP_DP = 3f
private const val MARK_BOTTOM_DP = 4f
private const val MARK_CLEARANCE_DP = 1f

/** The units the icons' paths are drawn in, and their strokes' width in them. */
private const val MARK_GRID = 24f
private const val MARK_STROKE = 2f

/**
 * Reads path data written with absolute M, L, Q, C and Z, which is all
 * `zenosyne_core::marks` writes. Anything else is skipped.
 */
internal fun parsePath(data: String): Path {
    val path = Path()
    val tokens = data.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }
    var index = 0
    while (index < tokens.size) {
        val token = tokens[index++]
        val n = mutableListOf<Float>()
        token.substring(1).toFloatOrNull()?.let { n += it }
        while (index < tokens.size) {
            n += tokens[index].toFloatOrNull() ?: break
            index++
        }
        when {
            token[0] == 'M' && n.size == 2 -> path.moveTo(n[0], n[1])
            token[0] == 'L' && n.size == 2 -> path.lineTo(n[0], n[1])
            token[0] == 'Q' && n.size == 4 -> path.quadTo(n[0], n[1], n[2], n[3])
            token[0] == 'C' && n.size == 6 -> path.cubicTo(n[0], n[1], n[2], n[3], n[4], n[5])
            token[0] == 'Z' && n.isEmpty() -> path.close()
        }
    }
    return path
}

/**
 * Which corners of a box meet another box directly above or below it. Those
 * are drawn square, so back-to-back items, or an item, the trip to the next
 * and the next, read as one continuous strip, as on the app's grids.
 */
internal class Corners(
    val topLeft: Boolean = false,
    val topRight: Boolean = false,
    val bottomRight: Boolean = false,
    val bottomLeft: Boolean = false,
) {
    /** Each corner's radius, as `Path.addRoundRect` takes them. */
    fun radii(radius: Float): FloatArray {
        val corner = { joined: Boolean -> if (joined) 0f else radius }
        val topLeft = corner(topLeft)
        val topRight = corner(topRight)
        val bottomRight = corner(bottomRight)
        val bottomLeft = corner(bottomLeft)
        return floatArrayOf(
            topLeft, topLeft, topRight, topRight,
            bottomRight, bottomRight, bottomLeft, bottomLeft,
        )
    }
}

/**
 * Finds the corners where boxes touch, as `zenosyne_core::calendar::layout`'s
 * `joined_corners` does for the app: one ends where the other starts, and the
 * other reaches under (or over) that corner. Boxes that overlap, like a trip
 * drawn over the end of the item before it, are not joined. Each box is its
 * left, top, right and bottom; edges within [tolerance] of each other meet.
 */
internal fun joinedCorners(boxes: List<FloatArray>, tolerance: Float): List<Corners> {
    val same = { a: Float, b: Float -> kotlin.math.abs(a - b) <= tolerance }
    val atOrBefore = { a: Float, b: Float -> a <= b + tolerance }
    val before = { a: Float, b: Float -> a < b - tolerance }
    // Whether `other` covers `x`, counting its left edge but not its right
    // one, or its right edge but not its left one.
    val coversLeft = { other: FloatArray, x: Float -> atOrBefore(other[0], x) && before(x, other[2]) }
    val coversRight = { other: FloatArray, x: Float -> before(other[0], x) && atOrBefore(x, other[2]) }
    return boxes.mapIndexed { index, box ->
        if (box[3] <= box[1]) return@mapIndexed Corners()
        var topLeft = false
        var topRight = false
        var bottomRight = false
        var bottomLeft = false
        boxes.forEachIndexed { otherIndex, other ->
            if (otherIndex == index || other[3] <= other[1]) return@forEachIndexed
            if (same(other[3], box[1])) {
                topLeft = topLeft || coversLeft(other, box[0])
                topRight = topRight || coversRight(other, box[2])
            }
            if (same(other[1], box[3])) {
                bottomLeft = bottomLeft || coversLeft(other, box[0])
                bottomRight = bottomRight || coversRight(other, box[2])
            }
        }
        Corners(topLeft, topRight, bottomRight, bottomLeft)
    }
}

internal class Hit(val box: Rect, val entry: WidgetEntry, val label: String)
internal class WidgetRow(val bitmap: Bitmap, val hits: List<Hit>)

/**
 * Draws the day. A widget's list can only hold whole views of a fixed set of
 * types, with no way to place one at a time of day, so the timeline is drawn as
 * one tall picture and handed to the list an hour at a time. Each row only
 * differs in where the canvas is translated, which keeps the seams invisible.
 */
internal class DayRenderer(
    private val data: WidgetDay,
    private val style: WidgetStyle,
    private val widthPx: Int,
    private val density: Float,
    private val fontScale: Float,
    private val bold: Typeface,
    private val regular: Typeface,
) {
    private val colors = style.colors
    private val hourHeight = dp(HOUR_HEIGHT_DP).roundToInt().toFloat()
    private val gutter = dp(style.gutter)
    private val laneWidth = max(1f, widthPx - gutter - dp(1f))
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val text = TextPaint(Paint.ANTI_ALIAS_FLAG)
    private val markStroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val markPaths: Map<String, Path> = data.markPaths.mapValues { parsePath(it.value) }

    private fun dp(value: Float) = value * density
    private fun sp(value: Float) = value * density * fontScale

    // A launcher can crop a row to its viewport. Keep the bitmap and the
    // native tap targets on the same pixel grid even in a narrower viewport.
    private fun rowBitmap(height: Int): Bitmap =
        Bitmap.createBitmap(widthPx, height, Bitmap.Config.ARGB_8888).apply { density = Bitmap.DENSITY_NONE }

    val allDayCount: Int get() = max(1, data.allDay.size)

    fun drawAllDayRow(index: Int, label: String): WidgetRow {
        val height = dp(ALL_DAY_ROW_DP).roundToInt()
        val bitmap = rowBitmap(height)
        val canvas = Canvas(bitmap)
        canvas.drawColor(colors.surface)
        drawLaneEdges(canvas, 0f, height.toFloat())
        if (index == 0) {
            drawLine(canvas, label, dp(2f), dp(13f), gutter - dp(4f), colors.muted, 10f, regular)
        }
        val entry = data.allDay.getOrNull(index)
        val hits = if (entry == null) emptyList() else {
            val box = RectF(gutter + dp(6f), dp(4f), widthPx - dp(7f), height - dp(5f))
            val paint = paint(entry)
            drawPiece(canvas, Piece(box), paint, invitation = entry.invitation)
            val left = box.left + dp(8f)
            val trailing = if (entry.checked == null) dp(8f) else dp(36f)
            drawLine(canvas, entry.title, left, box.centerY(), box.right - trailing - left, paint.ink, 14f, regular)
            entry.checked?.let { drawCompletion(canvas, box.right - trailing / 2f, box.centerY(), paint.ink, it) }
            listOfNotNull(hit(box, entry, entry.title, 0f, height.toFloat()))
        }
        if (index == allDayCount - 1) {
            fill.color = colors.edge
            canvas.drawRect(0f, height - dp(1f), widthPx.toFloat(), height.toFloat(), fill)
        }
        return WidgetRow(bitmap, hits)
    }

    private fun drawCompletion(canvas: Canvas, x: Float, y: Float, ink: Int, checked: Boolean) {
        val side = dp(14f) - dp(1.2f)
        val bounds = RectF(x - side / 2f, y - side / 2f, x + side / 2f, y + side / 2f)
        stroke.color = ink
        stroke.strokeWidth = dp(1.2f)
        canvas.drawRoundRect(bounds, dp(style.checkRadius), dp(style.checkRadius), stroke)
        if (checked) {
            val tick = Path().apply {
                moveTo(x - dp(3f), y)
                lineTo(x - dp(1f), y + dp(2f))
                lineTo(x + dp(3f), y - dp(2f))
            }
            canvas.drawPath(tick, stroke)
        }
    }

    fun drawHour(hour: Int): WidgetRow {
        val top = hour * hourHeight
        val bottom = top + hourHeight
        val bitmap = rowBitmap(hourHeight.toInt())
        val canvas = Canvas(bitmap)
        canvas.drawColor(colors.surface)
        canvas.translate(0f, -top)
        drawLaneEdges(canvas, top, bottom)
        drawGrid(canvas, hour)
        drawGrid(canvas, hour + 1)

        val reach = dp(style.shadowBlur + style.shadowY)
        val inRow = { box: RectF -> box.bottom + reach > top && box.top - reach < bottom }
        placement.first.forEach { if (inRow(it.box)) drawItem(canvas, it) }
        // Trips are decorative, so the item under a trip still gets the tap.
        placement.second.forEach { if (inRow(it.box)) drawTravel(canvas, it) }
        data.nowMinutes()?.let { minutes ->
            val y = minutes * hourHeight / 60f
            val radius = dp(style.needleRadius + 1f)
            if (y + radius > top && y - radius < bottom) drawNow(canvas, y)
        }
        val hits = placement.first.mapNotNull { place ->
            val item = place.item
            val label = listOf(item.entry.title, item.time).filter(String::isNotBlank).joinToString(", ")
            hit(place.box, item.entry, label, top, bottom)
        }
        return WidgetRow(bitmap, hits)
    }

    private fun hit(box: RectF, entry: WidgetEntry, label: String, top: Float, bottom: Float): Hit? {
        val rect = RectF(box)
        if (!rect.intersect(0f, top, widthPx.toFloat(), bottom)) return null
        rect.offset(0f, -top)
        val pixels = Rect()
        rect.round(pixels)
        return if (pixels.isEmpty) null else Hit(pixels, entry, label)
    }

    private fun drawLaneEdges(canvas: Canvas, top: Float, bottom: Float) {
        fill.color = colors.edge
        canvas.drawRect(gutter, top, gutter + dp(1f), bottom, fill)
        canvas.drawRect(widthPx - dp(1f), top, widthPx.toFloat(), bottom, fill)
    }

    /** The hour worth showing right now: the current one, or 8am on another day. */
    fun scrollHour(): Int =
        max(0, (data.nowMinutes() ?: (8 * 60 - data.dayStartMinutes)) / 60)

    private fun drawGrid(canvas: Canvas, hour: Int) {
        val y = hour * hourHeight
        stroke.color = colors.line
        stroke.strokeWidth = dp(1f)
        canvas.drawLine(gutter, y, widthPx.toFloat(), y, stroke)
        val label = data.hours.getOrNull(hour) ?: return
        text.typeface = regular
        text.textSize = sp(11f)
        text.color = colors.muted
        text.textAlign = Paint.Align.RIGHT
        // The first label would be cut by the top of the list.
        val baseline = if (hour == 0) y + text.textSize + dp(1f) else y + text.textSize * 0.36f
        canvas.drawText(label, gutter - dp(6f), baseline, text)
        text.textAlign = Paint.Align.LEFT
    }

    private fun drawNow(canvas: Canvas, y: Float) {
        stroke.color = colors.now
        stroke.strokeWidth = dp(2f)
        canvas.drawLine(gutter, y, widthPx.toFloat(), y, stroke)
        fill.color = colors.now
        canvas.drawCircle(gutter, y, dp(style.needleRadius), fill)
    }

    private open class Piece(val box: RectF) {
        var corners = Corners()
    }

    private class Place(val item: WidgetItem, box: RectF) : Piece(box)

    private class Trip(val travel: WidgetTravel, box: RectF) : Piece(box)

    private val placement by lazy {
        val items = data.items.map { item ->
            val lane = min(dp(item.railLimit.first), laneWidth * item.railLimit.second)
            val left = gutter + item.left.first * laneWidth + item.left.second * lane
            val width = item.width.first * laneWidth + item.width.second * lane
            val gap = min(dp(style.gap), width / 2f)
            Place(item, RectF(
                left + gap / 2f, item.start * hourHeight / 60f,
                left + width - gap / 2f, item.end * hourHeight / 60f,
            ))
        }
        val trips = items.mapNotNull { place ->
            val travel = place.item.travel ?: return@mapNotNull null
            val item = place.box
            if (item.top <= 0f) return@mapNotNull null
            val height = if (travel.minutes == 0) dp(style.travelLabelHeight)
                else max(travel.minutes * hourHeight / 60f, dp(style.travelMin))
            val width = if (travel.halfWidth) item.width() / 2f else item.width()
            Trip(travel, RectF(item.left, max(0f, item.top - height), item.left + width, item.top))
        }
        val pieces = items + trips
        val joined = joinedCorners(
            pieces.map { floatArrayOf(it.box.left, it.box.top, it.box.right, it.box.bottom) },
            tolerance = dp(0.25f),
        )
        pieces.zip(joined).forEach { (piece, corners) -> piece.corners = corners }
        items to trips
    }

    private fun paint(entry: WidgetEntry): EventPaint =
        if (entry.invitation) colors.invitation else entry.paints[style.schemeIndex]

    /** Fills a piece, square where it joins another, and draws its edge inside the box. */
    private fun drawPiece(
        canvas: Canvas,
        piece: Piece,
        paint: EventPaint,
        shadow: Boolean = true,
        invitation: Boolean = false,
    ) {
        val outline = Path()
        outline.addRoundRect(piece.box, piece.corners.radii(dp(style.radius)), Path.Direction.CW)
        if (shadow) fill.setShadowLayer(dp(style.shadowBlur), 0f, dp(style.shadowY), colors.shadow)
        fill.color = paint.fill
        canvas.drawPath(outline, fill)
        fill.clearShadowLayer()

        stroke.color = paint.edge
        stroke.strokeWidth = dp(if (invitation) 4f else 2f)
        if (invitation) stroke.pathEffect = DashPathEffect(floatArrayOf(dp(2f), dp(2f)), 0f)
        canvas.save()
        canvas.clipPath(outline)
        canvas.drawPath(outline, stroke)
        canvas.restore()
        stroke.pathEffect = null
    }

    private fun drawItem(canvas: Canvas, place: Place) {
        val item = place.item
        val box = place.box
        val paint = paint(item.entry)
        drawPiece(canvas, place, paint, invitation = item.entry.invitation)
        canvas.save()
        canvas.clipRect(box)
        if (item.rail) {
            drawRail(canvas, item, box, paint.ink)
        } else {
            val left = box.left + dp(style.padLeft)
            val width = box.right - dp(style.padRight) - left
            if (width >= 1f) {
                val textBottom = drawEventText(canvas, item, box, left, width, paint.ink)
                drawMarks(canvas, item, box, left, textBottom, paint.ink)
            }
        }
        canvas.restore()
    }

    private fun drawEventText(
        canvas: Canvas,
        item: WidgetItem,
        box: RectF,
        left: Float,
        width: Float,
        ink: Int,
    ): Float {
        // Match the timeline's title and time line heights, with room for the
        // user's Android font scale.
        val titleHeight = sp(16f)
        val timeHeight = sp(15f)
        val top = (box.height() - titleHeight).coerceIn(0f, dp(style.eventTop))
        val room = box.height() - top
        val times = item.time.lineSequence().filter(String::isNotEmpty)
            .take(((room - titleHeight) / timeHeight).toInt().coerceAtLeast(0)).toList()
        val titleLines = ((room - times.size * timeHeight) / titleHeight).toInt().coerceAtLeast(1)
        val title = item.entry.title.replace('\n', ' ')
        text.color = ink
        text.typeface = bold
        text.textSize = sp(13f)
        val titleLayout = StaticLayout.Builder.obtain(title, 0, title.length, text, width.toInt())
            .setIncludePad(false)
            .setLineSpacing(titleHeight - text.fontSpacing, 1f)
            .setMaxLines(titleLines)
            .setEllipsize(TextUtils.TruncateAt.END)
            .build()
        val titleWidth = text.measureText(title)
        val titleBaseline = titleLayout.getLineBaseline(0)
        canvas.save()
        canvas.translate(left, box.top + top)
        titleLayout.draw(canvas)
        if (times.isEmpty() && titleLayout.lineCount == 1 && titleWidth < width) {
            text.typeface = regular
            val whenText = item.time.lineSequence().firstOrNull().orEmpty()
            if (whenText.isNotEmpty()) {
                val full = " · $whenText"
                val label = if (text.measureText(full) <= width - titleWidth) full
                    else " · ${whenText.substringBefore(" – ")}"
                if (text.measureText(label) <= width - titleWidth) {
                    canvas.drawText(label, titleWidth, titleBaseline.toFloat(), text)
                }
            }
        }
        canvas.restore()
        var bottom = box.top + top + titleLayout.lineCount * titleHeight
        for (time in times) {
            drawLine(canvas, time, left, bottom + timeHeight / 2f, width, ink, 12f, regular)
            bottom += timeHeight
        }
        return bottom
    }

    private fun drawRail(canvas: Canvas, item: WidgetItem, box: RectF, ink: Int) {
        val marks = item.marks.mapNotNull(markPaths::get)
        val labelTop = box.top + dp(style.eventTop)
        val labelEnd = box.bottom - dp(4f + marks.size * 16f)
        val height = max(0f, labelEnd - labelTop)
        text.typeface = bold
        text.textSize = sp(13f)
        val title = item.entry.title.replace(Regex("\\s+"), " ")
        val needed = (text.measureText(title) + dp(12f)).coerceIn(dp(64f), dp(192f))
        val count = min(ceil(height / dp(200f)).toInt(), (height / needed).toInt()).coerceAtLeast(1)
        val slot = height / count
        for (index in 0 until count) {
            val width = max(0f, slot - dp(10f))
            val label = TextUtils.ellipsize(title, text, width, TextUtils.TruncateAt.END)
            canvas.save()
            canvas.translate(box.centerX(), labelTop + (index + 0.5f) * slot)
            canvas.rotate(90f)
            drawLine(canvas, label.toString(), -text.measureText(label, 0, label.length) / 2f,
                0f, width, ink, 13f, bold)
            canvas.restore()
        }
        marks.forEachIndexed { index, path ->
            drawMark(canvas, path, box.centerX() - dp(MARK_DP / 2f), labelEnd + dp(16f * index), ink)
        }
    }

    /**
     * The item's icons in its bottom-left corner, as on the app's grids: left
     * out where they would crowd the text above or reach past its right edge.
     */
    private fun drawMarks(
        canvas: Canvas,
        item: WidgetItem,
        box: RectF,
        left: Float,
        textBottom: Float,
        ink: Int,
    ) {
        val size = dp(MARK_DP)
        val top = box.bottom - dp(MARK_BOTTOM_DP) - size
        if (top < textBottom + dp(MARK_CLEARANCE_DP) || top < box.top) return
        var x = left
        for (name in item.marks) {
            val outline = markPaths[name] ?: continue
            if (x + size > box.right - dp(style.padRight)) break
            drawMark(canvas, outline, x, top, ink)
            x += size + dp(MARK_GAP_DP)
        }
    }

    private fun drawMark(canvas: Canvas, outline: Path, x: Float, y: Float, ink: Int) {
        val size = dp(MARK_DP)
        markStroke.color = ink
        markStroke.strokeWidth = max(1f, MARK_STROKE * size / MARK_GRID)
        val matrix = Matrix().apply {
            setScale(size / MARK_GRID, size / MARK_GRID)
            postTranslate(x, y)
        }
        val path = Path(outline)
        path.transform(matrix)
        canvas.drawPath(path, markStroke)
    }

    private fun drawTravel(canvas: Canvas, trip: Trip) {
        drawPiece(canvas, trip, trip.travel.paint, shadow = false)
        if (trip.box.height() + 0.01f < dp(style.travelLabelHeight)) return
        canvas.save()
        canvas.clipRect(trip.box)
        val left = trip.box.left + dp(style.padLeft)
        drawLine(canvas, trip.travel.label, left, trip.box.top + dp(style.travelLabelHeight) / 2f,
            trip.box.right - dp(style.padRight) - left, trip.travel.paint.ink, 11f, regular)
        canvas.restore()
    }

    /** One ellipsized line, vertically centred on [centre]. Returns where it ends below. */
    private fun drawLine(
        canvas: Canvas,
        value: String,
        left: Float,
        centre: Float,
        width: Float,
        color: Int,
        size: Float,
        face: Typeface,
    ): Float {
        text.typeface = face
        text.textSize = sp(size)
        val metrics = text.fontMetrics
        val bottom = centre + (metrics.descent - metrics.ascent) / 2
        if (width <= 0f) return bottom
        text.color = color
        val line = TextUtils.ellipsize(value.replace('\n', ' '), text, width, TextUtils.TruncateAt.END)
        val baseline = centre - (metrics.ascent + metrics.descent) / 2
        canvas.drawText(line, 0, line.length, left, baseline, text)
        return bottom
    }

}
