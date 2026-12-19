# Interface design

The bunny with a bow is moeland’s mascot. The welcome page shows the full illustration. The menu keeps the ears and blush. Once a model loads, the illustration disappears so the character has the stage to themselves. On the desktop, controls appear only when requested.

| Color | Value | Use |
|---|---|---|
| Cream | `#FFFAF7` | Menu background |
| Blush | `#FFE4EB` | Hover states, zoom badge and dividers |
| Berry | `#AA3861` | Icons, selection and quit action |
| Cocoa | `#553545` | Menu text |
| Honey | `#FFE5A2` | Bow and welcome accents |

## Choosing a look

The desktop menu and the web **Performance** panel organize choices under **Faces**, **Moves** and **Outfits**. Only categories with content appear. The first preview starts after 180 ms. While trying outfits, the current preview stays visible until the pointer rests on another outfit for 80 ms. Leaving a button starts a 120 ms grace period for crossing the gap. If no new outfit is under the pointer, the confirmed look returns. Click to apply immediately and keep browsing. Touch users can tap directly. Both hosts support pause and resume.

The desktop panel shows six rows of two choices. **Models** shows six cards in two rows and starts at the current character. Hover to see the full portrait, then click to load it. Each group remembers its scroll position. Use `moelandctl list` to search the full paths of long names.

The panel follows the character during a drag. Automatic placement favors the right side and reconsiders the side on release. Drag the title to set an offset from the canvas center. Double-click the title to restore automatic placement. **More** contains desktop, display and interaction controls. The overlay leaves keyboard focus with the current application.

## Web controls

The demo uses keyboard-accessible DOM controls and displays the model name without its filesystem path. On narrow screens the choices move below the character and the footer can wrap. The canvas context menu stays compact. Each host can disable the built-in menu, and the browser omits the quit action.

The parameter editor uses native search, list and slider controls beside the model or below it on narrow screens. Its clock stays stopped so the parameter being edited stays still.

## Text and fonts

The interface uses English. Model names and command labels come from the supplied files. The desktop uses egui’s built-in fonts for controls and a system or configured font for extra glyphs. The web demo uses DOM text for model names, commands and parameter layers.

## Gestures and timing

A tap completes on release. Movement beyond four logical pixels starts a drag. A head pat requires two changes of direction and enough travel relative to head width. Hovering near the face, repeated taps, two circles, short idle periods and returning after a long absence can all trigger reactions. Where possible, consecutive reactions avoid the last two clips.

The default blink interval is about 3–7 seconds. At Natural activity, subtle idle gestures occur about every 11–26 seconds, with occasional glances and head tilts. Intervals grow after three minutes without input. Pausing also freezes the behavior clock.

## Possible improvements

- Add search, favorites and recent models to the library. Provide a way to read clipped labels in full.
- Respect reduced-motion preferences.
- Add keyboard navigation and a compact, scrollable menu for small viewports and high pixel densities. Web hosts can already provide custom controls.
