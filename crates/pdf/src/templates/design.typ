#let d = json("data.json")

#let fade(hex, op) = rgb(hex).transparentize((1 - op) * 100%)

#let render-text(e) = box(
  width: e.w * 1pt,
  height: if e.h > 0 { e.h * 1pt } else { auto },
  {
    set text(
      font: e.font,
      size: e.size * 1pt,
      weight: e.weight,
      style: e.style,
      fill: fade(e.color, e.opacity),
      lang: "en",
    )
    set par(justify: e.align == "justify", leading: 0.62em, spacing: 0.62em, linebreaks: "optimized")
    let body = {
      for (i, line) in e.lines.enumerate() {
        if i > 0 { linebreak() }
        [#line]
      }
    }
    let h-align = if e.align == "center" { center } else if e.align == "right" { right } else { left }
    if e.valign == "middle" {
      if e.align == "center" { align(center + horizon, body) }
      else if e.align == "right" { align(right + horizon, body) }
      else { align(left + horizon, body) }
    } else if e.valign == "bottom" {
      if e.align == "center" { align(center + bottom, body) }
      else if e.align == "right" { align(right + bottom, body) }
      else { align(left + bottom, body) }
    } else {
      align(h-align, body)
    }
  },
)

#let qr-box(m, w, h, op) = box(width: w, height: h, {
  let n = m.size + 8
  let cx = w / n
  let cy = h / n
  place(top + left, rect(width: 100%, height: 100%, fill: white, stroke: none))
  for run in m.runs {
    let (ry, rx, rlen) = run
    place(top + left, dx: (rx + 4) * cx, dy: (ry + 4) * cy,
      rect(width: rlen * cx, height: cy, fill: fade("#000000", op), stroke: none))
  }
})

#let barcode-box(b, w, h, op) = box(width: w, height: h, {
  let cell = w / b.total
  for bar in b.bars {
    place(top + left, dx: bar.at(0) * cell,
      rect(width: bar.at(1) * cell, height: h, fill: fade("#000000", op), stroke: none))
  }
})

#let build-table(e, width) = {
  let cols = e.fracs.map(f => width * f)
  let header-cells = e.headers.map(h => {
    set text(
      font: e.style.header_font.font,
      size: e.style.header_font.size * 1pt,
      weight: e.style.header_font.weight,
      style: e.style.header_font.style,
      fill: rgb(e.style.header_text),
      lang: "en",
    )
    set par(leading: 0.6em, spacing: 0.6em, linebreaks: "optimized")
    for (i, line) in h.enumerate() {
      if i > 0 { linebreak() }
      [#line]
    }
  })
  let cells = ()
  for row in e.rows {
    for (ci, cell) in row.enumerate() {
      cells.push({
        set text(
          font: e.style.row_font.font,
          size: e.style.row_font.size * 1pt,
          weight: e.style.row_font.weight,
          style: e.style.row_font.style,
          fill: rgb(e.style.row_text),
          lang: "en",
        )
        set par(justify: e.col_justify.at(ci), leading: 0.6em, spacing: 0.6em, linebreaks: "optimized")
        for (i, line) in cell.enumerate() {
          if i > 0 { linebreak() }
          [#line]
        }
      })
    }
  }
  let bcol = fade(e.style.border, e.opacity)
  table(
    columns: cols,
    inset: (x, y) => if y == 0 { (x: 6pt, top: 12pt, bottom: 12pt) } else { (x: 6pt, top: 3pt, bottom: 3pt) },
    align: (col, row) => {
      let a = e.col_align.at(col)
      if a == "center" { center } else if a == "right" { right } else { left }
    },
    stroke: if e.style.border_w > 0 { e.style.border_w * 1pt + bcol } else { none },
    fill: (col, row) => {
      if row == 0 {
        fade(e.style.header_bg, e.opacity)
      } else if e.style.alt_bg != none and calc.even(row) {
        fade(e.style.alt_bg, e.opacity)
      } else if e.style.row_bg != none {
        fade(e.style.row_bg, e.opacity)
      } else { none }
    },
    table.header(..header-cells),
    ..cells,
  )
}

#let place-el(e, ox: 0.0, oy: 0.0) = {
  let body = if e.kind == "text" {
    render-text(e)
  } else if e.kind == "image" {
    image(e.path, width: e.w * 1pt, height: e.h * 1pt, fit: e.fit)
  } else if e.kind == "rect" {
    rect(
      width: e.w * 1pt,
      height: e.h * 1pt,
      fill: if e.fill == none { none } else { fade(e.fill, e.opacity) },
      stroke: if e.sw > 0 and e.stroke != none { e.sw * 1pt + fade(e.stroke, e.opacity) } else { none },
    )
  } else if e.kind == "circle" {
    box(width: e.w * 1pt, height: e.w * 1pt, circle(
      radius: e.w * 1pt / 2,
      fill: if e.fill == none { none } else { fade(e.fill, e.opacity) },
      stroke: if e.sw > 0 and e.stroke != none { e.sw * 1pt + fade(e.stroke, e.opacity) } else { none },
    ))
  } else if e.kind == "line" {
    line(length: e.w * 1pt, stroke: e.sw * 1pt + fade(e.stroke, e.opacity))
  } else if e.kind == "qr" {
    qr-box(e.matrix, e.w * 1pt, e.h * 1pt, e.opacity)
  } else if e.kind == "barcode" {
    barcode-box(e.bars, e.w * 1pt, e.h * 1pt, e.opacity)
  } else if e.kind == "table" {
    build-table(e, e.w * 1pt)
  } else {
    none
  }
  let content = if e.rot != 0 { rotate(e.rot * 1deg, origin: top + left, body) } else { body }
  place(top + left, dx: (e.x - ox) * 1pt, dy: (e.y - oy) * 1pt, content)
}

#let page-bg = context {
  place(bottom + right, dx: -36pt, dy: -22pt,
    text(size: 9pt, fill: rgb("#666666"), font: "Noto Sans", lang: "en")[Page #counter(page).display()])
}

#set page(
  width: d.page.w * 1pt,
  height: d.page.h * 1pt,
  margin: 0pt,
  fill: white,
  background: page-bg,
)

#let els = d.elements
#let tables = els.filter(e => e.kind == "table")
#let non-tables = els.filter(e => e.kind != "table")

#if tables.len() == 1 and tables.at(0).rot == 0 {
  context {
    let tbl = tables.at(0)
    let tx = tbl.x
    let ty = tbl.y
    let tw = tbl.w
    let mb = d.page.margin.bottom * (72 / 25.4)
    let page-bottom = d.page.h - mb
    let built = build-table(tbl, tw * 1pt)
    let th = measure(built, width: tw * 1pt).height
    let beside(e) = e.x >= tx + tw or e.x + e.w <= tx
    let below = non-tables.filter(e => e.y > ty and e.y < d.page.h and not beside(e))
    let first-below = below.fold(d.page.h, (acc, e) => calc.min(acc, e.y))
    let fits = ty * 1pt + th <= calc.min(first-below, page-bottom) * 1pt
    if fits {
      for e in non-tables { place-el(e) }
      place-el(tbl)
    } else {
      let above = non-tables.filter(e => not (e.y > ty and e.y < d.page.h and not beside(e)))
      let page-top = d.page.margin.top * (72 / 25.4)
      page(
        margin: (top: page-top * 1pt, left: tx * 1pt, right: (d.page.w - tx - tw) * 1pt, bottom: mb * 1pt),
        {
          for e in above { place-el(e, ox: tx, oy: page-top) }
          v(calc.max(0pt, (ty - page-top) * 1pt))
          built
          [#metadata(none) <after-table>]
          context {
            let pos = locate(<after-table>).position()
            let last-below = below.fold(first-below, (acc, e) => calc.max(acc, e.y + calc.max(e.at("h", default: 0.0), 14.0)))
            let below-height = (last-below - first-below) * 1pt
            if pos.y + 15pt + below-height > (d.page.h - mb) * 1pt {
              pagebreak()
            }
          }
          v(15pt)
          block(width: tw * 1pt, breakable: false, {
            for e in below { place-el(e, ox: tx, oy: first-below) }
          })
        },
      )
    }
  }
} else {
  for e in non-tables { place-el(e) }
  for t in tables { place-el(t) }
}
