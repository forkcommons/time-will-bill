#let d = json("data.json")
#let look = d.look
#let doc = d.doc
#let t = look.theme
#let is-rtl = look.rtl

#let accent = rgb(t.accent)
#let ink = rgb(t.ink)
#let muted = rgb(t.muted)
#let line-col = rgb(t.line)
#let panel = rgb(t.panel)
#let header-fg = rgb(t.header_fg)
#let header-bg = if t.header_bg == none { none } else { rgb(t.header_bg) }
#let title-col = rgb(t.title_color)

#let fonts = if t.serif {
  ("Noto Serif", "Noto Sans Arabic", "Noto Sans Hebrew", "Noto Sans Symbols 2")
} else {
  ("Noto Sans", "Noto Sans Arabic", "Noto Sans Hebrew", "Noto Sans Symbols 2")
}

#let pic-content(p) = {
  let w = if p.width_mm == none and p.height_mm == none { 40mm } else if p.width_mm == none { auto } else { p.width_mm * 1mm }
  let h = if p.height_mm == none { auto } else { p.height_mm * 1mm }
  image(p.path, width: w, height: h, fit: "contain")
}

#let every-bg = {
  for p in doc.pictures {
    if p.every {
      place(top + left, dx: p.x_mm * 1mm, dy: p.y_mm * 1mm, pic-content(p))
    }
  }
}

#set page(
  width: look.width_pt * 1pt,
  height: look.height_pt * 1pt,
  margin: (
    top: look.margins.top * 1mm,
    right: look.margins.right * 1mm,
    bottom: look.margins.bottom * 1mm,
    left: look.margins.left * 1mm,
  ),
  background: if doc.pictures.len() > 0 { every-bg } else { none },
  footer: context {
    let total = counter(page).final().first()
    set text(size: 7.5pt, fill: muted, font: fonts)
    grid(
      columns: (1fr, auto),
      align: (start, end),
      if look.footer_text == none { [] } else { [#look.footer_text] },
      if look.page_numbers [
        #doc.page_label #counter(page).display() #doc.of_label #total
      ] else { [] },
    )
  },
)

#set text(font: fonts, size: 9.5pt, fill: ink, lang: "en", dir: if is-rtl { rtl } else { ltr })
#set par(leading: 0.62em, spacing: 0.85em, justify: false)

#let rich(content) = {
  if content == none { return }
  for (pi, para) in content.paragraphs.enumerate() {
    if pi > 0 { v(0.35em) }
    par(leading: 0.56em, spacing: 0.55em, {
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

#let label(txt) = if t.label_upper { upper(txt) } else { txt }

#let label-line(txt) = text(size: t.label_size * 1pt, weight: "bold", fill: muted, tracking: 0.05em)[#label(txt)]

#let qr-box(q, size) = box(width: size, height: size, {
  place(top + left, rect(width: 100%, height: 100%, fill: white, stroke: 0.4pt + line-col))
  let cell = size / (q.size + 8)
  for run in q.runs {
    let (ry, rx, rlen) = run
    place(top + left, dx: (rx + 4) * cell, dy: (ry + 4) * cell,
      rect(width: rlen * cell, height: cell, fill: black, stroke: none))
  }
})

// Extra pictures that show on the first page only (behind the text).
#for p in doc.pictures {
  if not p.every {
    place(top + left, dx: p.dx_mm * 1mm, dy: p.dy_mm * 1mm, pic-content(p))
  }
}

// ---------------------------------------------------------------------------
// Header: seller and document details
// ---------------------------------------------------------------------------

#let seller-block = block({
  if doc.logo != none {
    image(doc.logo, width: 50mm, height: 14mm, fit: "contain")
    v(1.2mm)
  }
  text(size: 11.5pt, weight: "bold")[#doc.seller.name]
  for sline in doc.seller_lines {
    v(0.18em)
    text(size: 8pt, fill: muted)[#sline]
  }
})

#let doc-block = block({
  text(
    size: t.title_size * 1pt,
    weight: "bold",
    fill: title-col,
    tracking: t.title_tracking * 1em,
  )[#if t.title_upper { upper(doc.title) } else { doc.title }]
  v(2.5mm)
  let meta-cells = ()
  meta-cells.push(text(fill: muted)[#doc.number_label])
  meta-cells.push(text(weight: "bold")[#doc.number])
  meta-cells.push(text(fill: muted)[#doc.issue_label])
  meta-cells.push(text[#doc.issue_date])
  if doc.due_date != none {
    meta-cells.push(text(fill: muted)[#doc.due_label])
    meta-cells.push(text[#doc.due_date])
  }
  if doc.reference != none and doc.reference != "" {
    meta-cells.push(text(fill: muted)[#doc.reference_label])
    meta-cells.push(text[#doc.reference])
  }
  text(size: 8.5pt)[
    #grid(
      columns: (auto, auto),
      column-gutter: 3.5mm,
      row-gutter: 1.6mm,
      align: (end, end),
      ..meta-cells,
    )
  ]
  if doc.stamp != none {
    let sc = rgb(doc.stamp.color)
    v(3mm)
    align(end, box(
      inset: (x: 3.6mm, y: 1.5mm),
      radius: 1.2mm,
      stroke: 1.8pt + sc,
      text(size: 12pt, weight: "bold", fill: sc, tracking: 0.09em)[#doc.stamp.text],
    ))
  }
})

#if t.header_panel {
  block(width: 100%, fill: panel, stroke: 0.5pt + line-col, radius: 2mm, inset: 4.5mm)[
    #grid(columns: (1fr, auto), column-gutter: 8mm, align: (start, end), seller-block, doc-block)
  ]
} else {
  grid(columns: (1fr, auto), column-gutter: 8mm, align: (start, end), seller-block, doc-block)
}

#v(3.5mm)
#if t.style == "classic" {
  line(length: 100%, stroke: 1.4pt + accent)
  v(0.8mm)
  line(length: 100%, stroke: 0.4pt + accent)
} else if t.style == "minimal" {
  line(length: 100%, stroke: 0.6pt + ink)
} else {
  line(length: 100%, stroke: 1.2pt + accent)
}
#v(4.5mm)

// ---------------------------------------------------------------------------
// Parties: buyer and project (or reason for a credit note)
// ---------------------------------------------------------------------------

#let buyer-block = block({
  label-line(doc.buyer_label)
  v(1.8mm)
  text(size: 10.5pt, weight: "bold")[#doc.buyer.name]
  for bline in doc.buyer_lines {
    v(0.35em)
    text(size: 8.5pt, fill: muted)[#bline]
  }
})

#let side-block = if doc.project != none {
  block({
    label-line(doc.project.label)
    v(1.8mm)
    text(size: 10.5pt, weight: "bold")[#doc.project.name]
    if doc.project.code != none and doc.project.code != "" {
      v(0.35em)
      text(size: 8.5pt, fill: muted)[#doc.project.code]
    }
    if doc.project.description != none and doc.project.description != "" {
      v(0.35em)
      text(size: 8.5pt, fill: muted)[#doc.project.description]
    }
  })
} else { none }

#if side-block != none {
  grid(columns: (1fr, 1fr), column-gutter: 10mm, buyer-block, side-block)
} else {
  buyer-block
}

#if doc.reason != none {
  v(4mm)
  block(width: 100%, fill: panel, stroke: 0.5pt + line-col, radius: if t.rounded { 1.5mm } else { 0mm }, inset: (x: 3.5mm, y: 2.8mm))[
    #label-line(doc.reason_label)
    #v(1.2mm)
    #text(size: 9pt)[#rich(doc.reason)]
  ]
}

#v(5mm)

// ---------------------------------------------------------------------------
// Line items table
// ---------------------------------------------------------------------------

#let amount-header = if doc.currency != "" { doc.columns.amount + ", " + doc.currency } else { doc.columns.amount }

#let col-specs = (
  (1fr, start, doc.columns.description),
  if doc.show_quantity { (20mm, end, doc.columns.quantity) } else { none },
  if doc.show_unit_price { (28mm, end, doc.columns.unit_price) } else { none },
  (30mm, end, amount-header),
).filter(x => x != none)

#let col-widths = col-specs.map(x => x.at(0))
#let col-aligns = col-specs.map(x => x.at(1))
#let headers = col-specs.map(x => text(size: 7.5pt, weight: "bold", fill: header-fg)[#label(x.at(2))])

#let ncols = col-widths.len()
#let cells = ()

#if doc.lines.len() == 0 {
  cells.push(table.cell(colspan: ncols, align: center, text(fill: muted)[#doc.no_items]))
} else {
  for (idx, item) in doc.lines.enumerate() {
    let desc-cell = {
      rich(item.description)
      if item.note != none {
        v(0.2em)
        text(size: 8pt, fill: muted)[#rich(item.note)]
      }
    }
    let qty-cell = if item.quantity == none { [] } else { text(dir: ltr)[#item.quantity] }
    let price-cell = if item.unit_price == none { [] } else { text(dir: ltr)[#item.unit_price] }
    let amt-cell = text(weight: "bold", dir: ltr)[#item.amount]
    cells.push(desc-cell)
    if doc.show_quantity { cells.push(qty-cell) }
    if doc.show_unit_price { cells.push(price-cell) }
    cells.push(amt-cell)
  }
}

#table(
  columns: col-widths,
  inset: (x: 2.2mm, y: 2.4mm),
  align: (col, row) => col-aligns.at(col),
  stroke: (x, y) => if y == 0 { (bottom: t.table_rule * 1pt + accent) } else { (bottom: t.row_rule * 1pt + line-col) },
  fill: (x, y) => if y == 0 { header-bg } else { none },
  table.header(..headers),
  ..cells,
)

#v(4.5mm)

// ---------------------------------------------------------------------------
// Totals, payments
// ---------------------------------------------------------------------------

#let total-entries = ()
#if doc.subtotal != none {
  total-entries.push((doc.subtotal_label, doc.subtotal, false, false))
}
#if doc.discount != none {
  total-entries.push((doc.discount.label, doc.discount.amount, false, false))
}
#for tax in doc.taxes {
  total-entries.push((tax.label, tax.amount, false, false))
}
#let total-value = if doc.currency != "" { doc.currency + " " + doc.total } else { doc.total }
#total-entries.push((doc.total_label, total-value, true, true))
#if doc.payments.len() > 0 or doc.amount_paid != none or doc.balance_due != none {
  total-entries.push(none)
}
#for payment in doc.payments {
  total-entries.push((payment.label, payment.amount, false, false))
}
#if doc.amount_paid != none {
  total-entries.push((doc.amount_paid.label, doc.amount_paid.amount, false, false))
}
#if doc.balance_due != none {
  total-entries.push((doc.balance_due.label, doc.balance_due.amount, false, true))
}

#let totals-grid = {
  for row in total-entries {
    if row == none {
      v(1.5mm)
    } else {
      let (lbl, val, is-total, strong) = row
      if is-total {
        v(0.5mm)
        line(length: 100%, stroke: 0.7pt + accent)
        v(0.6mm)
      }
      let l = if strong { text(size: 10.5pt, weight: "bold")[#lbl] } else { text(size: 9pt, fill: muted)[#lbl] }
      let vv = if strong { text(size: 10.5pt, weight: "bold", dir: ltr)[#val] } else { text(size: 9pt, dir: ltr)[#val] }
      grid(
        columns: (1fr, auto),
        column-gutter: 4mm,
        align: (if is-rtl { end } else { start }, if is-rtl { start } else { end }),
        l, vv,
      )
      if is-total {
        v(0.6mm)
        line(length: 100%, stroke: 1.2pt + accent)
      }
    }
  }
}

#let totals-box = if t.totals_style == "box" {
  block(width: 82mm, breakable: false, fill: panel, stroke: 0.5pt + line-col, radius: if t.rounded { 2mm } else { 0mm }, inset: 4mm, totals-grid)
} else if t.totals_style == "rules" {
  block(width: 82mm, breakable: false, {
    line(length: 100%, stroke: 0.6pt + accent)
    v(1.6mm)
    totals-grid
  })
} else {
  block(width: 82mm, breakable: false, {
    line(length: 100%, stroke: 0.5pt + line-col)
    v(1.6mm)
    totals-grid
  })
}

#if is-rtl {
  align(left, totals-box)
} else {
  align(right, totals-box)
}

// ---------------------------------------------------------------------------
// Bottom: payment, notes, terms, signature
// ---------------------------------------------------------------------------

#let has-payment = doc.payment_details != none or doc.qr != none
#let has-texts = doc.notes != none or doc.terms != none

#let payment-block = if has-payment {
  if t.payment_style == "box" {
    block(width: 100%, breakable: false, fill: panel, stroke: 0.5pt + line-col, radius: if t.rounded { 2mm } else { 0mm }, inset: 4mm)[
      #label-line(doc.payment_label)
      #v(1.5mm)
      #if doc.payment_details != none {
        text(size: 8.5pt)[#rich(doc.payment_details)]
      }
      #if doc.qr != none {
        v(2.5mm)
        qr-box(doc.qr, 28mm)
      }
    ]
  } else {
    block(width: 100%, breakable: false)[
      #label-line(doc.payment_label)
      #v(1.5mm)
      #line(length: 100%, stroke: 0.5pt + line-col)
      #v(2mm)
      #if doc.payment_details != none {
        text(size: 8.5pt)[#rich(doc.payment_details)]
      }
      #if doc.qr != none {
        v(2.5mm)
        qr-box(doc.qr, 28mm)
      }
    ]
  }
} else { none }

#let notes-terms-block = block(breakable: false, {
  if doc.notes != none {
    label-line(doc.notes_label)
    v(1.5mm)
    text(size: 8.5pt)[#rich(doc.notes)]
  }
  if doc.notes != none and doc.terms != none { v(3.5mm) }
  if doc.terms != none {
    label-line(doc.terms_label)
    v(1.5mm)
    text(size: 8.5pt)[#rich(doc.terms)]
  }
})

#let content-width-pt = look.width_pt - (look.margins.left + look.margins.right) * (72 / 25.4)
#let narrow = content-width-pt < 400

#if has-payment or has-texts {
  v(5.5mm)
  if narrow {
    if payment-block != none {
      payment-block
      if has-texts { v(4mm) }
    }
    if has-texts { notes-terms-block }
  } else {
    block(breakable: false, grid(
      columns: (1fr, 1fr),
      column-gutter: 8mm,
      if payment-block != none { payment-block } else { [] },
      if has-texts { notes-terms-block } else { [] },
    ))
  }
}

#if doc.signature != none {
  v(9mm)
  block(width: doc.signature.line_width_mm * 1mm, breakable: false, {
    line(length: 100%, stroke: 0.6pt + ink)
    v(1.6mm)
    text(size: 8.5pt, fill: muted)[#doc.signature.label]
    if doc.signature.name != none and doc.signature.name != "" {
      v(0.4em)
      text(size: 9pt, weight: "bold")[#doc.signature.name]
    }
    if doc.signature.date != none and doc.signature.date != "" {
      v(0.3em)
      text(size: 8pt, fill: muted)[#doc.signature.date_label: #doc.signature.date]
    }
  })
}
