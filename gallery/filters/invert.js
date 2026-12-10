// A filter for <ak-live filter="filters/invert.js">: the picture with light and dark changed
// over. The smallest possible one: it draws the picture and lays a white area over it whose
// colours are taken away from the picture's.
export function draw(frame, paint, settings, size) {
  paint.globalCompositeOperation = 'source-over';
  paint.drawImage(frame, 0, 0, size.width, size.height);
  paint.globalCompositeOperation = 'difference';
  paint.fillStyle = settings?.tint || '#ffffff';
  paint.fillRect(0, 0, size.width, size.height);
  paint.globalCompositeOperation = 'source-over';
}
