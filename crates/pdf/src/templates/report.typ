#let d = json("data.json")
#let accent = rgb(d.accent)
#let ink = rgb("#111827")
#let muted = rgb("#64748b")
#let line-col = rgb("#dde3ea")
#let alt-bg = rgb("#f0f4f8")
#let group-bg = rgb("#e8edf3")
#let header-line = rgb("#334155")
#let white = rgb("#ffffff")
#let is-rtl = d.rtl
#let fonts = ("Noto Sans", "Noto Sans Arabic", "Noto Sans Hebrew", "Noto Sans Symbols 2")

#set page(
  width: d.page_w * 1pt,
  height: d.page_h * 1pt,
  margin: (
    top: d.margins.top * 1mm,
    right: d.margins.right * 1mm,
    bottom: d.margins.bottom * 1mm,
    left: d.margins.left * 1mm,
  ),
  fill: white,
  footer: context {
    let total = counter(page).final().first()
    set text(size: 7.5pt, fill: muted, font: fonts)
    grid(
      columns: (1fr, auto),
      align: (start, end),
      if d.footer_text == none { [] } else { [#d.footer_text] },
      if d.page_numbers [Page #counter(page).display() of #total] else { [] },
    )
  },
)

#set text(font: fonts, size: 9pt, fill: ink, lang: "en", dir: if is-rtl { rtl } else { ltr })
#set par(leading: 0.62em, spacing: 0.8em, justify: false)

#let lines-block(lines) = {
  for (i, line) in lines.enumerate() {
    if i > 0 { linebreak() }
    [#line]
  }
}

#let rich(content) = {
  if content == none { return }
  for (pi, para) in content.paragraphs.enumerate() {
    if pi > 0 { v(0.4em) }
    par(leading: 0.6em, spacing: 0.6em, {
      for (li, line) in para.enumerate() {
        if li > 0 { linebreak() }
        if line.bullet {
          box(width: 0.9em, text(fill: accent)[•])
          h(0.25em)
        }
        for span in line.spans {
          if span.bold and span.italic { strong(emph(span.text)) }
          else if span.bold { strong(span.text) }
          else if span.italic { emph(span.text) }
          else { [#span.text] }
        }
      }
    })
  }
}

#let section-title(title) = {
  if title != none and title != "" {
    text(size: 12pt, weight: "bold", fill: accent)[#title]
    v(2mm)
  }
}

// ---------------------------------------------------------------------------
// Header
// ---------------------------------------------------------------------------

#if d.heading != none and d.heading != "" {
  text(size: 11pt, weight: "bold")[#d.heading]
  v(2mm)
}

#if d.title != none and d.title != "" {
  text(size: 18pt, weight: "bold", fill: accent)[#d.title]
}
#if d.subtitle != none and d.subtitle != "" {
  v(1.5mm)
  text(size: 10pt, fill: muted)[#d.subtitle]
}
#v(2mm)
#line(length: 100%, stroke: 2pt + accent)
#v(3mm)

#if d.meta_left.len() > 0 or d.meta_right.len() > 0 {
  text(size: 8.5pt, fill: muted)[
    #grid(
      columns: (1fr, auto),
      column-gutter: 8mm,
      align: (start, end),
      lines-block(d.meta_left),
      [#lines-block(d.meta_right)],
    )
  ]
}

#if d.filters != none {
  v(1.5mm)
  text(size: 8pt, fill: muted, style: "italic")[#d.filters]
}

// ---------------------------------------------------------------------------
// Sections
// ---------------------------------------------------------------------------

#let render-table(s) = {
  section-title(s.title)
  let cols = s.widths.map(w => w * 1pt)
  let header-cells = s.headers.map(h => {
    set text(size: 10pt, weight: "bold", fill: white)
    set par(leading: 0.6em, spacing: 0.6em, linebreaks: "optimized")
    lines-block(h)
  })
  let cells = ()
  for c in s.cells {
    if c.colspan > 1 {
      cells.push(table.cell(colspan: c.colspan, {
        if s.row_styles.at(0) == "__never__" { none }
        set text(size: 9pt, weight: "bold", fill: if c.at("empty", default: false) { muted } else { accent }, style: if c.at("empty", default: false) { "italic" } else { "normal" })
        set par(leading: 0.6em, spacing: 0.6em, linebreaks: "optimized")
        align(start, lines-block(c.lines))
      }))
    } else {
      cells.push({
        set text(size: 8.5pt)
        set par(leading: 0.55em, spacing: 0.55em, linebreaks: "optimized")
        lines-block(c.lines)
      })
    }
  }
  let total-cells = ()
  let has-totals = s.totals != none
  if has-totals {
    for c in s.totals {
      total-cells.push({
        set text(size: 9pt, weight: "bold", fill: if s.highlight_totals { white } else { ink })
        set par(leading: 0.55em, spacing: 0.55em, linebreaks: "optimized")
        lines-block(c)
      })
    }
  }
  let all-cells = cells + total-cells
  let nrows = s.row_styles.len()
  table(
    columns: cols,
    inset: (x: 6pt, y: 5pt),
    align: (col, row) => {
      let a = s.aligns.at(col)
      if a == "center" { center } else if a == "right" { right } else { left }
    },
    fill: (col, row) => {
      let st = s.row_styles.at(row)
      if st == "header" { accent }
      else if st == "group" { group-bg }
      else if st == "subtotal" { group-bg }
      else if st == "totals" { if s.highlight_totals { accent } else { alt-bg } }
      else if st == "empty" { white }
      else if st == "alt" { alt-bg } else { white }
    },
    stroke: (x, y) => {
      if y == 0 { (bottom: 1.5pt + header-line) } else { (bottom: 0.5pt + line-col) }
    },
    table.header(..header-cells),
    ..all-cells,
  )
  if s.note != none and s.note != "" {
    v(2mm)
    text(size: 8pt, fill: muted, style: "italic")[#s.note]
  }
}

#let render-chart(s) = {
  section-title(s.title)
  if s.bars.len() == 0 {
    if s.empty_text != none {
      text(fill: muted, style: "italic")[#s.empty_text]
    }
  } else {
    for b in s.bars {
      grid(
        columns: (32%, 1fr, auto),
        column-gutter: 6pt,
        align: (start, start, end),
        text(size: 8.5pt)[#b.label],
        box(width: 100%, height: 11pt, {
          place(top + left, rect(width: 100%, height: 100%, fill: alt-bg, radius: 1.5pt, stroke: none))
          if b.pct > 0 {
            place(top + left, rect(width: b.pct * 1%, height: 100%, fill: accent, radius: 1.5pt, stroke: none))
          }
        }),
        text(size: 8.5pt, weight: "bold")[#b.value_text],
      )
      v(2.2mm)
    }
  }
}

#let render-keyvalues(s) = {
  section-title(s.title)
  let cells = ()
  for row in s.rows {
    cells.push({
      set text(size: 9pt, weight: "bold", fill: muted)
      set par(leading: 0.6em, spacing: 0.6em)
      lines-block(row.label)
    })
    cells.push({
      set text(size: 9.5pt)
      set par(leading: 0.6em, spacing: 0.6em, linebreaks: "optimized")
      lines-block(row.value)
    })
  }
  table(
    columns: (34%, 1fr),
    inset: (x: 8pt, y: 6pt),
    align: left + top,
    fill: (col, row) => if calc.even(row) { white } else { rgb("#f8fafc") },
    stroke: 0.5pt + line-col,
    ..cells,
  )
  if s.note != none and s.note != "" {
    v(2mm)
    text(size: 8pt, fill: muted, style: "italic")[#s.note]
  }
}

#let render-text(s) = {
  section-title(s.title)
  text(size: 9.5pt)[#rich(s.rich)]
}

#let render-signature(s) = {
  section-title(s.title)
  let specs = s.columns.map(c => 1fr)
  let cells = ()
  for c in s.columns {
    cells.push(block({
      line(length: 100%, stroke: 0.6pt + ink)
      v(2mm)
      text(size: 9.5pt, weight: "bold")[#c.title]
      for l in c.lines {
        v(1.2mm)
        text(size: 9pt)[#lines-block(l)]
      }
    }))
  }
  grid(columns: specs, column-gutter: 8mm, ..cells)
}

#for s in d.sections {
  v(5mm)
  if s.kind == "table" { render-table(s) }
  else if s.kind == "chart" { render-chart(s) }
  else if s.kind == "keyvalues" { render-keyvalues(s) }
  else if s.kind == "text" { render-text(s) }
  else if s.kind == "signature" { render-signature(s) }
}
