---
status: amended
date: 2026-12-26
---
# Images as slots with a fit and a layer

## Context

A photograph can fill its box, sit in a rounded frame, or lie behind the title.
The deck carries the picture and its alternative text alone, so the theme makes each choice.

## Decision

A slot lies in the `front` layer with the content or in the `back` layer as a backdrop.
A backdrop takes exactly one image, and only front regions must stay apart.
The emitter labels its box like each other box, so an item answers to the box that holds it.

An `image` style gives a picture alone in its slot a `fit`, a `radius`, a `shadow`, and a `scrim`.
The design rules judge text over a scrim on a mid gray and warn about text over a bare picture.

## Alternatives

A syntax for frames in the deck would mix style with content.

## Consequences

A theme offers a hero or a picture beside text with no new syntax.
Text over a picture lighter than a mid gray can lose its contrast.

## Confirmation

A boundary test reads a covering picture back as its box.
Reconsider the gray when a theme sets text over light photographs.
