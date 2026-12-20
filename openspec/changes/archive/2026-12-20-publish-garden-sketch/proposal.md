# Proposal

## Why

A garden maintainer needs to publish a linked note and its playable sketch together. The demo should show that a Markdown edit can reach a published page without breaking the sketch or its links ([#156](https://github.com/codekiln/sitesync/issues/156)).

## What Changes

- Publish a fictional pair of linked notes and a small lantern sketch through the home page's existing Pages copy.
- Test the build before and after a Markdown edit, including the local script and asset.
- Show how to hand selected Logseq and Quartz output to sitesync and check the paths on each host.

## Capabilities

### Modified Capabilities

- `demo-deploy` adds a linked garden example to the home page's static build.

## Impact

The home page build gains a small independent example generator. The publishing workflow checks the example's public paths.
