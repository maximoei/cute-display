# Cute Display

Another firmware for the [Habity bedside clock](https://habity.design/products/bedside-clock).
It is an alarm clock. It shows the time, the weather and the planes near you on its
e-paper screen, and plays sounds to help you fall asleep. It is installed next
to Habity's own firmware, and one command brings Habity's firmware back.

This is a fork of [mjfcolas/cute-display](https://github.com/mjfcolas/cute-display). It
has everything that the original has, and [what this fork adds](#what-this-fork-adds).

| | |
| --- | --- |
| ![The alarm clock in the minimal look](docs/images/alarm-minimal.png) | ![The same screen, white on black](docs/images/alarm-minimal-night.png) |
| ![The alarm clock](docs/images/alarm.png) | ![The weather](docs/images/weather.png) |
| ![The radar](docs/images/radar.png) | ![The system app](docs/images/system.png) |

## What this fork adds

The new settings leave the clock as the original has it until you change them. Only the
wake-up light is different from the start: it comes up more softly.

- [Minimal look](docs/apps/alarm/README.md#the-minimal-look): only the time and the next
  alarm on the screen, and settings that show one thing at a time. Every app has it.
- [Brightness of the backlight](docs/apps/system/README.md#settings): from 0 to 100 %,
  with very small steps for a dark bedroom.
- [White on black](docs/apps/system/README.md#settings): always, or only at night.
- [Dutch](docs/apps/system/README.md#settings): all the screens, next to English.
- [Wake-up light](docs/apps/alarm/README.md#the-wake-up-light): how long before the alarm
  it starts, and how bright it gets.
- [Volume](docs/apps/alarm/README.md#the-volume): one for the alarm, one for the morning
  update.
- [Morning update](docs/apps/alarm/README.md#the-morning-update): a spoken message after
  you stop the alarm, for example with the weather and the trains. A server that you
  choose prepares it.
- [Home Assistant](docs/apps/alarm/README.md#home-assistant): see and set the alarm of
  each day there too.
- [Updates over Wi-Fi](docs/apps/system/README.md#updates): from the clock itself, when
  you ask for it.

## Apps

- [Alarm clock](docs/apps/alarm/README.md): the time, a wake-up time for each day, and
  a sunrise before it.
- [Weather](docs/apps/weather/README.md): today, the next hours, the week.
- [Radar](docs/apps/radar/README.md): the aircraft around you.
- [Zen](docs/apps/zen/README.md): a sound to fall asleep to, while the lights dim.
- [Timer](docs/apps/timer/README.md): a countdown, pomodoro rounds, or a nap that wakes
  you with the light.
- [Breathe](docs/apps/breathe/README.md): breathe to a rhythm, while the lights and a
  sound rise and fall with you.
- [System](docs/apps/system/README.md): opens the other apps, and holds the settings.

## Install

1. [Install the original](docs/install.md) and set it up. This page also says what you
   need, how to back up the clock, and how to go back to Habity's firmware.
2. Download `cute-display-minimalist.bin` from
   [this fork's latest release](https://github.com/maximoei/cute-display/releases/latest).
3. With the clock plugged in, open a terminal in the folder of that file, and run:

   ```sh
   cute-display install cute-display-minimalist.bin
   ```

After that, [update over Wi-Fi](docs/apps/system/README.md#updates).

> [!IMPORTANT]
> If you run the original's setup again, it may offer to update the clock. Decline it: it
> would replace this fork with the original.

A problem? See [Troubleshooting](docs/troubleshooting.md).

## More

- [Changelog](CHANGELOG.md): what each release changes.
- [Updating](UPDATING.md): what to know before you update. The installer shows it.
- [Notice](NOTICE.md): license, data sources, not affiliated with Habity.
- [Development](docs/development.md): building, flashing, and how the project is made.
