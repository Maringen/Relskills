# Relskills backend — deck style sheet

**Style sentence.** A technical walkthrough in the product's own colours: calm
white pages, indigo type, dark code surfaces that look like a terminal, and the
dashboard's five node colours reserved for the data model.

## Backgrounds

- Cover and closing: `#0E1226` (deep indigo-black)
- Content: `#FFFFFF`
- Data: `#FFFFFF` with card fills, no band

## Colors

| Role | Value |
| --- | --- |
| Main text | `#14172B` |
| Muted text | `#5B6178` |
| Primary accent (indigo) | `#667EEA` |
| Secondary accent (violet) | `#764BA2` |
| Card background | `#F4F5FC` |
| Accent tint, light | `#EDEFFD` |
| Accent tint, violet | `#F3EEFB` |
| Border | `#E2E4F1` |
| On-dark text | `#FFFFFF` |
| On-dark muted | `#9AA2C4` |
| Panel on dark | `#171D33` |
| Hairline on dark | `#2A3252` |
| Code background | `#0F1424` |
| Code text | `#E7EAF6` |
| Code dim / comment | `#8B93B0` |
| Code keyword accent | `#B9A6FF` |

Data-model and chart colours — the dashboard's own node palette, used only where
they carry meaning (one colour per node label):

| Label | Value |
| --- | --- |
| Employee | `#42A5F5` |
| Skill | `#F44336` |
| Position | `#FF9800` |
| Department | `#4CAF50` |
| Project | `#9C27B0` |

## Fonts

- Titles and body: **Inter** (the demo page's own stack)
- Code and identifiers: **JetBrains Mono**
- Title sizes: 40 pt page title, 16 pt kicker, 64–88 pt hero
- Body sizes: 15 pt body, 12–13 pt captions, 11–12 pt code

## Layout library

- Cover: `cover_dark_minimal`
- Content: `three_column_cards`, `two_column_comparison`, `timeline_horizontal`,
  `hero_big_number`, `two_by_two_grid`
- Data: `kpi_cards_row`, `chart_with_insight`
- Closing: `closing_cta`

## Grid

Canvas 1280 × 720. Left margin 80, right edge 1200, page number at 1200 / 676.
Kicker at y 62, page title at y 86, content from y 190 to 640. Card gap 24.
Nothing decorative without meaning: no accent bars, no corner blocks.
