# Spec Delta

## Purpose

Defines how pictures, videos and sounds are shown.

## ADDED Requirements

### Requirement: Show without copying

F3 and Enter SHALL show pictures, videos and sounds of a server without a copy on this computer. The desktop app shows pictures itself. Everything else opens in the program of the system.

#### Scenario: Look at a picture of a server
- **WHEN** the person views a picture on a server
- **THEN** the picture appears, and only this file can be read with its address

#### Scenario: Jump in a video
- **WHEN** the player jumps to another place in a video
- **THEN** Ferro reads from that place and not everything before it

#### Scenario: No desktop
- **WHEN** the console app runs without a desktop
- **THEN** it tells that pictures, videos and sounds need one
