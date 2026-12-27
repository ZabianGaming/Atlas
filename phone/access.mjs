import { createRemoteJWKSet, jwtVerify } from 'jose';

let issuerForKeys;
let keys;

export function accessSettings(env) {
  const issuer = env.ATLAS_ACCESS_ISSUER;
  const audience = env.ATLAS_ACCESS_AUD;
  if (typeof issuer !== 'string' || !/^https:\/\/[a-z0-9-]+\.cloudflareaccess\.com$/.test(issuer)
    || typeof audience !== 'string' || !/^[a-f0-9]{64}$/.test(audience)) return null;
  const owner = typeof env.OWNER_EMAIL === 'string' ? env.OWNER_EMAIL.trim().toLowerCase() : '';
  if (!owner.includes('@')) return null;
  return { issuer, audience, owner };
}

export function isDesktop(claims) {
  return claims.sub === '' && typeof claims.common_name === 'string'
    && /^[a-f0-9]{32}\.access$/.test(claims.common_name);
}

export function isOwner(claims, owner) {
  return typeof claims.email === 'string' && claims.email.toLowerCase() === owner;
}

export async function accessClaims(request, { issuer, audience }) {
  // The Static Assets router does not forward ctx.access. Verify the assertion
  // from the gateway with its rotating public keys and the app's own audience.
  const token = request.headers.get('Cf-Access-Jwt-Assertion');
  if (!token) return null;
  if (issuer !== issuerForKeys) {
    keys = createRemoteJWKSet(new URL('/cdn-cgi/access/certs', issuer));
    issuerForKeys = issuer;
  }
  try {
    const { payload } = await jwtVerify(token, keys, {
      issuer, audience, algorithms: ['RS256'], requiredClaims: ['exp'],
    });
    return payload;
  } catch {
    return null;
  }
}
