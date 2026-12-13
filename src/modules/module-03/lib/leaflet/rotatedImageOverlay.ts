import type L from "leaflet";

/**
 * Leaflet's `ImageOverlay` can only draw a north-up rectangle. A flight photo
 * is that rectangle turned by the camera heading about its centre, so the
 * overlay is given the photo's unrotated box as its bounds and this module
 * appends the turn to the transform Leaflet writes on every reset and zoom
 * animation.
 *
 * With the transform origin at the top-left corner, Leaflet's
 * `translate3d(offset) [scale(s)]` followed by
 * `translate(w/2, h/2) rotate(θ) translate(-w/2, -h/2)` keeps the image
 * centre where Leaflet put it and turns the picture around it, both at rest
 * and while a zoom animation scales it. Clicks follow the turned picture
 * because hit-testing honours CSS transforms.
 */

/** The parts of a Leaflet `ImageOverlay`, public and internal, this module uses. */
interface RotatableOverlay {
  _map?: L.Map | null;
  _reset(): void;
  _animateZoom(event: L.ZoomAnimEvent): void;
  getEvents(): L.LeafletEventHandlerFnMap;
  getElement(): HTMLImageElement | undefined;
  _aapRotationDeg?: number;
  _aapPatched?: boolean;
}

/**
 * The transform suffix that turns an element of `width` × `height` CSS
 * pixels by `degrees` clockwise about its centre, given a top-left origin;
 * empty for no turn. Pure.
 */
export function rotationTransformSuffix(width: number, height: number, degrees: number): string {
  if (!Number.isFinite(degrees) || degrees % 360 === 0) return "";
  const cx = width / 2;
  const cy = height / 2;
  return ` translate(${cx}px, ${cy}px) rotate(${degrees}deg) translate(${-cx}px, ${-cy}px)`;
}

function appendRotation(overlay: RotatableOverlay): void {
  const image = overlay.getElement();
  if (!image) return;
  image.style.transformOrigin = "0 0";
  const width = Number.parseFloat(image.style.width) || 0;
  const height = Number.parseFloat(image.style.height) || 0;
  image.style.transform += rotationTransformSuffix(width, height, overlay._aapRotationDeg ?? 0);
}

/**
 * Turns `overlay` by `degrees` clockwise about the centre of its bounds and
 * keeps it turned through later resets and zoom animations. Safe to call
 * again with a new angle, before or after the overlay is on a map.
 */
export function setOverlayRotation(overlay: L.ImageOverlay, degrees: number): void {
  const target = overlay as unknown as RotatableOverlay;
  target._aapRotationDeg = degrees;
  if (!target._aapPatched) {
    const proto = Object.getPrototypeOf(target) as RotatableOverlay;
    const map = target._map;
    // The map keeps the handlers it got from getEvents() when the overlay was
    // added; swap them for the patched ones.
    const previous = map ? target.getEvents() : null;
    target._reset = function reset(this: RotatableOverlay) {
      proto._reset.call(this);
      appendRotation(this);
    };
    target._animateZoom = function animateZoom(this: RotatableOverlay, event: L.ZoomAnimEvent) {
      proto._animateZoom.call(this, event);
      appendRotation(this);
    };
    target._aapPatched = true;
    if (map && previous) {
      // Leaflet accepts a context after an event map; its typings omit it.
      const events = map as unknown as {
        on(handlers: L.LeafletEventHandlerFnMap, context: unknown): void;
        off(handlers: L.LeafletEventHandlerFnMap, context: unknown): void;
      };
      events.off(previous, target);
      events.on(target.getEvents(), target);
    }
  }
  if (target._map) target._reset();
}
