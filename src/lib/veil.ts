/**
 * A sheet's dim closes it when clicked, as a click outside a macOS popover does: but only a click
 * that began on the dim. A press that began in the sheet (selecting a name by dragging past its
 * edge, say) and ended on the dim made a click there too, as browsers do, and the sheet closed with
 * everything typed in it. Caught here once, for every sheet, before any of them hears it.
 */
export function keepSheetsOnDrag() {
  let pressedOn: EventTarget | null = null;
  document.addEventListener("pointerdown", (e) => (pressedOn = e.target), true);
  document.addEventListener(
    "click",
    (e) => {
      const veil = e.target instanceof Element && e.target.classList.contains("modal-veil") ? e.target : null;
      if (veil && pressedOn !== veil) e.stopPropagation();
    },
    true,
  );
}
