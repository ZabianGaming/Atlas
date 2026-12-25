const MAX_PHOTO = 25 * 1024 * 1024;
const TYPES = new Set(['image/png', 'image/jpeg', 'image/gif', 'image/webp']);
const privateHeaders = { 'Cache-Control': 'private, no-store', 'X-Content-Type-Options': 'nosniff' };

function imageType(bytes) {
  const starts = (...signature) => signature.every((byte, index) => bytes[index] === byte);
  if (starts(137, 80, 78, 71, 13, 10, 26, 10)) return 'image/png';
  if (starts(255, 216, 255)) return 'image/jpeg';
  const label = new TextDecoder().decode(bytes.subarray(0, 12));
  if (label.startsWith('GIF87a') || label.startsWith('GIF89a')) return 'image/gif';
  if (label.startsWith('RIFF') && label.endsWith('WEBP')) return 'image/webp';
}

async function readPhoto(request, size) {
  if (!request.body) return null;
  const bytes = new Uint8Array(size);
  const reader = request.body.getReader();
  let offset = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return offset === size ? bytes : null;
    if (offset + value.length > size) {
      await reader.cancel();
      return null;
    }
    bytes.set(value, offset);
    offset += value.length;
  }
}

export async function photoResponse(request, bucket, workspace, id) {
  const empty = status => new Response(null, { status, headers: privateHeaders });
  if (!bucket) return empty(503);
  const key = workspace + '/' + id;
  const requestedWorkspace = request.headers.get('X-Atlas-Workspace');
  if (requestedWorkspace !== null && requestedWorkspace !== workspace) return empty(409);
  if (request.method === 'PUT') {
    const origin = request.headers.get('Origin');
    if ((origin && origin !== new URL(request.url).origin) || request.headers.get('Sec-Fetch-Site') === 'cross-site') {
      return empty(403);
    }
    if (!requestedWorkspace) return empty(409);
    const length = Number(request.headers.get('Content-Length'));
    if (!Number.isInteger(length) || length < 1 || length > MAX_PHOTO) return empty(413);
    if (await bucket.head(key)) return empty(204);
    const bytes = await readPhoto(request, length);
    const contentType = bytes && imageType(bytes);
    if (!contentType) return empty(415);
    // Desktop attachment IDs are immutable, including when two uploads race.
    await bucket.put(key, bytes, { httpMetadata: { contentType }, onlyIf: { etagDoesNotMatch: '*' } });
    return empty(204);
  }
  if (request.method !== 'GET' && request.method !== 'HEAD') return empty(405);
  const photo = request.method === 'HEAD' ? await bucket.head(key) : await bucket.get(key);
  if (!photo) return empty(404);
  const type = photo.httpMetadata?.contentType;
  if (!TYPES.has(type)) return empty(415);
  return new Response(photo.body ?? null, {
    headers: { ...privateHeaders, 'Content-Type': type, 'Content-Length': String(photo.size) },
  });
}
