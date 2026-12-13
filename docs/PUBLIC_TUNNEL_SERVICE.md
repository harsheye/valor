# Valor Public Media Links

## Current boundary

Valor Share is a LAN server. It can authenticate a viewer and serve HLS, but it
does not create an internet-reachable address. A public link requires a relay
service with a stable HTTPS hostname. The relay must never ask the browser to
connect directly to the user's private address.

## Proposed flow

1. The installed Valor desktop agent authenticates to the Valor account service
   with a device key. The private key remains in the Windows credential store.
2. The agent opens one outbound TLS WebSocket to the relay and sends a tunnel
   identifier plus a short-lived connection proof.
3. The user chooses a media item and expiration policy in Valor. The account
   service returns a random link such as `https://share.valor.example/s/<id>`.
4. A viewer opens the link. The relay validates the link, applies rate and
   connection limits, and multiplexes the viewer's HTTP/HLS requests through the
   already-open agent connection.
5. The agent authorizes the requested fingerprint against the local share rule
   and returns the existing HLS playlist and segment responses. The relay does
   not receive the user's library catalog.

## Security requirements

- Links are 128-bit or longer random capabilities and are stored hashed.
- Every link has an owner, media fingerprint, creation time, expiry time,
  maximum viewers, and revocation state.
- A link can be revoked immediately from the desktop app and the website.
- The relay enforces request, byte, connection, and concurrent-viewer limits.
- Agent and relay use mutually authenticated, rotating session keys. Media
  requests are authorized again at the agent.
- The relay strips forwarding headers and never forwards a local IP address.
- The service requires abuse reporting, audit logs, retention limits, and a
  clear owner consent flow before public sharing is enabled.

## Service components

- `valor-relay` handles HTTPS links, agent WebSockets, multiplexing, quotas,
  revocation, and health checks.
- `valor-account` handles device registration, login, link metadata, and token
  rotation.
- The website handles sign-in, active links, revoke, expiry, and usage totals.
- The desktop agent adds outbound tunnel management and public-link controls.

## Required deployment decisions

Implementation cannot be completed from this desktop-only repository until the
following are selected.

- Public hostname and DNS provider
- Relay deployment target and storage
- Account and identity provider
- Bandwidth quota and retention policy
- Whether media bytes are allowed to pass through the relay or a separate
  object/media edge is required

The existing desktop executable can continue to serve LAN links while this
service is deployed. A public link should not be advertised until the relay,
TLS certificate, quotas, and revocation path are live.
