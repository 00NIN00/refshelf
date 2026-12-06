---
name: Personal media library prototype
description: Desktop-first dark media workspace, documented from prototype.html.
colors:
  background: "#171717"
  panel: "#1e1e1e"
  raised: "#2b2b2b"
  chrome: "#1c1c1c"
  hover: "#333"
  divider: "#303030"
  text: "#eeeeec"
  muted: "#b4b4b1"
  dim: "#969693"
  accent: "#bad2bd"
  danger: "#f2a4a4"
  action-background: "#e1e5df"
  action-text: "#202620"
  selection-background: "#343a33"
  selection-outline: "#98b19b"
  popup: "#292929"
typography:
  body:
    fontFamily: '"Segoe UI", system-ui, sans-serif'
    fontSize: "13px"
    fontWeight: 400
  title:
    fontFamily: '"Segoe UI", system-ui, sans-serif'
    fontSize: "21px"
    fontWeight: 600
    lineHeight: "28px"
    letterSpacing: "-0.35px"
  file-title:
    fontFamily: '"Segoe UI", system-ui, sans-serif'
    fontSize: "16px"
    fontWeight: 500
    lineHeight: 1.4
  label:
    fontFamily: '"Segoe UI", system-ui, sans-serif'
    fontSize: "12px"
rounded:
  thumbnail: "4px"
  chip: "5px"
  control: "6px"
  card: "7px"
  popover: "10px"
  dialog: "12px"
spacing:
  card-inset: "4px"
  compact: "6px"
  row: "8px"
  gallery-gap: "14px"
  inspector-inset: "18px"
  canvas-inset: "24px"
components:
  button-primary:
    backgroundColor: "{colors.action-background}"
    textColor: "{colors.action-text}"
    rounded: "{rounded.control}"
    padding: "6px 11px"
  button-ghost:
    textColor: "{colors.muted}"
    rounded: "{rounded.control}"
    padding: "6px 11px"
  media-card-selected:
    backgroundColor: "{colors.selection-background}"
    rounded: "{rounded.card}"
    padding: "4px"
  popover:
    backgroundColor: "{colors.popup}"
    rounded: "{rounded.popover}"
    padding: "8px"
---

# Design System: Personal media library prototype

## Overview

This is the interactive browser prototype of RefShelf: Windows desktop first, Linux later. The Eagle-inspired direction is an original, flat, dark workspace whose media carries the visual interest. Native Segoe UI is deliberate for this operating surface. The product name does not add a logo or name to the upper-left navigation area.

Product requirements, the independent Rust-core/CLI architecture direction and the current prototype-only boundary are recorded in [the project context](../outputs/PRODUCT.md). This design file describes the existing UI; it does not authorize desktop implementation or establish Electron as the owner of library logic.

**Key Characteristics:**

- Dense navigation, flexible media canvas, optional file inspector.
- Quiet neutral chrome, muted green selection, restrained borders.
- Grid presentation only; tiles, square and natural proportions are variations.
- No application logo/name in the upper-left and no bottom status bar.

## Colors

### Primary

The pale sage accent marks keyboard focus and checkboxes. Selection uses the separate muted selection tokens; primary action buttons use the light action background and dark action text. Do not replace every selected surface with a bright accent fill.

### Neutral

The background anchors the canvas. Chrome covers the sidebar, title bar and inspector; popup is the floating menu/dialog surface. Text, muted and dim create descending emphasis, with divider providing quiet structural separation. Panel and raised are declared palette primitives; the present implementation also uses local neutral variants rather than consistently applying these two variables. Treat that as a current implementation detail, not a requirement to add more shades.

Danger is reserved for destructive actions and validation; excluded filter chips also use a subdued red treatment. Tag dots have existing per-tag colors.

## Typography

Use the shared native font stack throughout; there is no display face. The page title uses the title role, file names in the inspector use file-title, and metadata/captions use label. Popup titles are 14px/600, dialog headings 18px/600, shortcuts 11px, and format badges 10px. Counts use tabular figures. Media filenames truncate in the grid and wrap in the inspector. Below 740px the page title becomes 19px.

## Layout

At the usual desktop width, a 32px simulated title bar sits above a full-height three-column shell: 216px navigation, flexible canvas, 288px inspector. The canvas has 24px horizontal padding and a 14px gallery gap. Thumbnails default to 4:3 and cover their frame; the inspector and expanded preview contain the whole image. The adjustable desktop preview target is initially 174px, with a 130–300px slider. Natural-proportion mode uses CSS columns; it does not add a list view.

At 1650px and above, navigation/inspector become 228px/310px. At 1150px and below, navigation becomes 190px and the inspector becomes a closable 288px overlay. At 740px and below, navigation becomes a 230px drawer with scrim, canvas insets become 14px, gallery gaps 10px and target thumbnail width 145px. Popovers clamp to an 8px viewport margin and scroll internally. These compact layouts support prototype inspection; they do not establish a mobile-native product scope.

## Elevation & Depth

Persistent surfaces are flat and separated by tone or a one-pixel divider. Floating popovers use `0 12px 40px #0008`; dialogs use `0 20px 80px #000a` with `#0009` backdrop. Responsive drawers/inspector overlays and toasts also use shadows. Do not add resting shadows to the media grid.

Popover/dialog entry animates for 120ms with ease-out and a 3px upward settle, only when reduced motion is not requested. There is no ambient UI animation.

## Shapes

Use compact, gently rounded rectangles from the frontmatter. Thumbnail corners are tighter than their surrounding cards; dialog corners are broader. Borders, outlines and clipping define shapes without decorative gradients. Window buttons remain square. Utility icons are thin outlined SVGs, generally 18px with 1.6px stroke; smaller contexts use 15–17px icons.

## Components

- **Buttons:** primary is light and semibold; ghost is muted and gains a hover fill; outline adds a quiet border. Standard buttons are at least 32px high, icon buttons 30px square. Keyboard focus has a visible 2px accent outline with 2px offset. Existing compact controls are intentional desktop density, not a universal touch-target prescription.
- **Search and fields:** dark fill, quiet one-pixel stroke, 6px corners. Toolbar search is 34px high, expands with available space and changes its border on focus. Its text query covers filenames, notes and tag names. A combobox suggests tags; arrows select a suggestion, Enter selects an exact tag or creates the typed tag, Shift+Enter excludes it. Mouse controls provide the same actions. Text fields, selects and notes share the native font.
- **Navigation:** full-width 35px rows with icon, truncating label and right-aligned count. The current row uses a muted green-gray fill. Collection overflow controls appear on hover or keyboard focus. The sidebar begins directly with library navigation.
- **Media cards:** 4px inset, 7px corners and filename below media. Hover adds a neutral fill; selected adds the muted fill and one-pixel outline. Format badges distinguish GIF/video; an existing star marks favorites. Selection and keyboard focus are separate states.
- **Tags and filters:** compact chips and removable file tags. Included tags are green-gray, NOT tags are red-gray with explicit exclusion wording/state. AND means all included tags, OR means any included tag; NOT always excludes. No nested Boolean builder is established.
- **Popover and dialog:** searchable/scrollable option lists, right-aligned primary completion, close affordance, constrained viewport fit. Tag-filter edits are drafted until Apply; file-tag edits apply immediately.
- **Inspector and preview:** editable tags, manual collection memberships and notes accompany dimensions/type/date. GIFs are real animated image assets; video uses native playback controls in the inspector/expanded preview. Preview supports previous/next navigation.
- **Import review:** every import route stages files in one 680px-wide dialog before committing. Desktop uses a 200px preview column and flexible metadata column; at 580px and below it stacks with a horizontal preview strip. Tags and one manual collection apply to the batch; creating a collection is inline. Cancel discards pending files and new tags. Ctrl+Enter confirms; Enter adds/creates a tag. Temporary-file limits remain visible.
- **Keyboard:** gallery cards use one roving tab stop and directional navigation; menus, popovers and dialogs retain visible focus. Letter shortcuts apply outside text fields; native form controls keep their normal behavior. The help dialog lists commands, while every action remains available through visible buttons and menus.
- **Manual collection entry:** the current manual collection has a visible “Добавить файлы” button and a specific empty state. Its 760px picker offers media thumbnails with native checkboxes, filename/tag search and a selected count. Existing members are marked and disabled; pending selection survives search and commits as memberships, preserving files and other collections. Ctrl+Enter confirms. The picker links to importing new files into that collection. Smart collections do not expose these controls.

## Do's and Don'ts

- **Do** preserve quiet chrome so the media remains dominant.
- **Do** preserve visible focus, accessible control names, reduced-motion handling and viewport-constrained menus.
- **Do** keep manual collections as explicit memberships and smart collections as strict saved filters; saved filter edits require their update action.
- **Do** communicate prototype limits accurately: demo metadata/preferences use browser local storage; imported file data is temporary until reload; window controls simulate native actions.
- **Don't** add an upper-left app logo/name, a bottom status bar or a list view.
- **Don't** present this prototype as a real file store or claim Windows/Linux integration, disk scanning, file copying, synchronization or persistence of imported media.
- **Don't** turn unverified compact-layout behavior or local CSS inconsistencies into permanent design rules. Recheck the actual implementation and rendered state when changing them.
