#ifndef NOWPLAYING_H
#define NOWPLAYING_H

#include <stdlib.h>
#include "unistd.h"
#include "stdbool.h"

struct Metadata {
    const char *title;
    const char *artist;
    const char *album;
    const void *albumArtwork;
    size_t albumArtworkLength;
    const char *albumArtworkChecksum;
    double timestamp;
    double duration;
    double elapsedTime;
};

void nowplaying_ready(void);
void nowplaying_on_exit(void);
void registerNowplaying(void);
int nativeLoop(void);
void quit(void);

bool IsPlaying(void);
void GetMetadata(struct Metadata *metadata);
void PlayPause(void);
void Play(void);
void Pause(void);
void Stop(void);
void Previous(void);
void Next(void);
void SetElapsedTime(double elapsedTime);

extern void onInfoChange(void);
extern void onPlayerChange(void);
extern void onStatusChange(void);

#endif