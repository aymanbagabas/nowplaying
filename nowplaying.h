#include "stdbool.h"

struct Metadata {
    bool isPlaying;
    const char *title;
    const char *artist;
    const char *album;
    const void *albumArtwork;
    size_t albumArtworkLength;
    const char *albumArtworkChecksum;
    long int timestamp;
    double duration;
    double elapsedTime;
};

extern void nowplaying_ready(void);
extern void nowplaying_on_exit(void);
void registerNowplaying(void);
void nativeEnd(void);
int nativeLoop(void);
void nativeStart(void);
void quit(void);

struct Metadata *GetMetadata(void);
void TogglePlayPause(void);
void Play(void);
void Pause(void);
void Previous(void);
void Next(void);
void SetElapsedTime(double elapsedTime);
