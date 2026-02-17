# SwiftRail SDK Publishing Guide

This guide explains how to publish the SwiftRail SDK as a scoped public npm package.

Current package:

1. `@0takuc0mrade/swiftrail-sdk`
2. `https://www.npmjs.com/package/@0takuc0mrade/swiftrail-sdk`

## Prerequisites

1. npm login works (`npm whoami`)
2. 2FA enabled on npm account, or publish token configured
3. SDK artifacts exist in `frontend/pkg` (`sdk.js`, `sdk_bg.wasm`, type files)

## Publish flow (this repo)

1. Bump SDK version in `sdk/Cargo.toml`
2. Prepare package:

```bash
./scripts/publish_sdk_npm.sh @0takuc0mrade swiftrail-sdk
```

3. Publish:

```bash
cd dist/npm-sdk
npm publish --access public
```

## Verify release

```bash
npm view @0takuc0mrade/swiftrail-sdk version
npm i @0takuc0mrade/swiftrail-sdk
```

## Common errors

1. `You cannot publish over the previously published versions`
Increase version in `sdk/Cargo.toml`, then re-run publish steps.
2. `EOTP`
Enter your npm 2FA OTP code and retry.
3. `ENEEDAUTH`
Run `npm adduser` / `npm login` first.
