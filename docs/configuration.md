# Configuration

The file has the format of nats-server's configuration, of which a part is read. The
case of keys does not matter. Keys that are not read are logged and ignored, except those
that restrict what clients may do: with one of these, the broker does not start. `include`
and `$VARIABLES` are refused too.

```
listen: 127.0.0.1:4222
jetstream {
  store_dir: "/var/lib/tedge-broker"
  runtime_dir: "/run/tedge-broker"
  sync_interval: 1m
}
mqtt {
  listen: 127.0.0.1:1883
  listeners: [
    # For devices on the network, with client certificates
    { name: "child devices", port: 8883, interface: eth1, wait: true
      tls { cert_file: server.pem, key_file: server.key, ca_file: ca.pem, verify: true } }
  ]
}
```

| Key | Meaning | Default |
|---|---|---|
| `listen`, or `host` and `port` | Address for NATS clients | `127.0.0.1:4222` |
| `server_name` | Name shown to NATS clients, and to hubs | `tedge-broker` |
| `max_payload` | Largest message, such as `1MB` | 1 MiB |
| `max_connections` | Clients at a time, on all listeners | by the open files the process may have |
| `tls`, `authorization`, `no_auth_user`, `accounts`, `system_account`, `operator` | [Below](#tls-and-authorization) | everyone may connect |
| `websocket` | NATS over websockets (and MQTT on `/mqtt`): `listen`, `tls` or `no_tls: true`, `same_origin`, `allowed_origins`, `handshake_timeout` | off |
| `leafnodes` | `remotes`, each with `url`, `credentials`, `tls`, `deny_imports` and `deny_exports`; and `reconnect` | none |

## `jetstream`

Without this block, nothing is stored: MQTT sessions and retained messages end with the
broker.

| Key | Meaning | Default |
|---|---|---|
| `store_dir` | Directory for all that is stored | in the directory for temporary files |
| `sync_interval` | How often to sync to the disk: messages younger than this can be lost in a power cut, but not in a crash. `always` syncs before each acknowledgement | `1m` |
| `runtime_dir` | Directory in RAM (tmpfs) for messages that need not reach the disk before the next sync, to spare the flash | that of the systemd unit, or none |
| `domain` | JetStream domain, for a hub | none |

## `mqtt`

Without this block, MQTT is off.

| Key | Meaning | Default |
|---|---|---|
| `listen`, or `host` and `port` | Address for MQTT clients | port 1883 on `host` of NATS |
| `tls`, `authorization` | Of MQTT clients alone; without `authorization`, that of the NATS clients applies | |
| `websocket` | As above, on any path | off |
| `listeners` | More listeners, see below | none |
| `max_keepalive` | Longest keep alive, in seconds, that a client may use | no limit |
| `max_queued_messages` | Messages queued for a session | 10,000 |

Each entry of `listeners` has its own `tls` and `authorization`, and is for any client
without them. Clients share the sessions and retained messages of the main listener, but
may not use the JetStream API.

| Key | Meaning | Default |
|---|---|---|
| `name` | For the log | its port |
| `listen`, or `host` and `port` | Address; the port is required | the host of `mqtt` |
| `interface` | Listen on an address of this network interface | |
| `wait` | Start without this listener if its address cannot be used yet, and open it once it can | `false`: the broker does not start |

## Limits

What clients are slow to take, or miss while offline, is kept in memory and on disk up to
a limit, which depends on the memory of the device, or of the container or service
if that has less (such as systemd's `MemoryMax=`). They can all be set:

| Key | Meaning | Default | with 64 MiB | with 1 GiB |
|---|---|---|---|---|
| `mqtt.max_queued_bytes` | For one MQTT session; 0 for no limit | 1/64 of the memory, at most 16 MiB | 1 MiB | 16 MiB |
| `mqtt.max_total_queued_bytes` | For all MQTT sessions; 0 for no limit | 1/32 | 2 MiB | 32 MiB |
| `max_pending` | For one NATS client | 1/64, at most 16 MiB | 1 MiB | 16 MiB |

Beyond a limit, new messages for that session are dropped if it is offline, and
publishers wait for up to 5 seconds if it is connected.

## TLS and authorization

The `tls` and `authorization` blocks follow nats-server. An `mqtt` block can have
its own `tls`, and its own `authorization`; without one, MQTT clients use the
broker's users.

```
tls {
  cert_file: "/etc/tedge/device-local-certs/server.pem"
  key_file: "/etc/tedge/device-local-certs/server.key"
  ca_file: "/etc/tedge/device-local-certs/ca.pem"
  verify_and_map: true          # the client certificate picks the user
}
authorization {
  users = [
    {user: "CN=tedge-agent"}    # matched against the certificate subject
    {user: device, password: "...", permissions: {
      publish: {allow: ["te.>"], deny: ["te.device.main.service.>"]}
      subscribe: ["te", "te.>", "_INBOX.>"]
    }}
  ]
}
no_auth_user: device             # clients without credentials
```

- With `verify_and_map`, a user's name is matched against the certificate's
  e-mail and DNS subject alternative names, then its subject (`CN=alice,O=Acme`).
- Permissions are NATS subjects. MQTT `te/#` is the two subjects `te` and `te.>`,
  so both must be allowed to subscribe to it.
- NATS clients get `-ERR 'Permissions Violation ...'` for a denied publish or
  subscription. MQTT clients get SUBACK failure (0x80) for a denied
  subscription, and a denied publish is acknowledged and dropped, as mosquitto does.
- Passwords are compared in plain text, so keep the configuration file readable only by the broker.
