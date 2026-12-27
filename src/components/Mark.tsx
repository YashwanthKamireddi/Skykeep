import icon from "../assets/skykeep-mark.png";
import icon2x from "../assets/skykeep-mark@2x.png";
import icon3x from "../assets/skykeep-mark@3x.png";

/**
 * Skykeep's icon, the same drawing the dock and launcher show, so the first screen someone sees
 * is the app they will find later. Drawn from the icon grid's master (the tile with its margin)
 * at exactly the size it is shown, once per screen density: scaled down by the engine instead,
 * a large picture came out soft, like a pasted screenshot.
 */
export function Mark({ className }: { className?: string }) {
  return (
    <img
      className={className}
      src={icon}
      srcSet={`${icon} 1x, ${icon2x} 2x, ${icon3x} 3x`}
      width={100}
      height={100}
      alt=""
      aria-hidden="true"
      draggable={false}
    />
  );
}
