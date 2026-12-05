# __FRIENDLY__

__ABOUT__

An app for Axis cameras (ACAP, aarch64), built with [acapkit](acapkit/).

```
git clone --recurse-submodules <this repository>
node acapkit/tools/acap.mjs build .                        the package: build/*.eap
node acapkit/tools/acap.mjs deploy . --env camera.env      install and start on a camera
```

`camera.env` holds `ip`, `username` and `password` of a camera. It is never committed.
