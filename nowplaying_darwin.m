#import "nowplaying_darwin.h"
#import <Cocoa/Cocoa.h>
#import <CommonCrypto/CommonDigest.h>
#import <Foundation/Foundation.h>
#import <PrivateMediaRemote/PrivateMediaRemote.h>

@interface NSData (NSData_SHA256)
- (NSString *)sha256;
@end

@implementation NSData (NSData_SHA256)
- (NSString *)sha256 {
    // Create byte array of unsigned chars
    unsigned char sha256Buffer[CC_SHA256_DIGEST_LENGTH];

    // Create 16 byte SHA256 hash value, store in buffer
    CC_SHA256(self.bytes, (unsigned int)self.length, sha256Buffer);

    // Convert unsigned char buffer to NSString of hex values
    NSMutableString *output =
    [NSMutableString stringWithCapacity:CC_SHA256_DIGEST_LENGTH * 2];
    for (int i = 0; i < CC_SHA256_DIGEST_LENGTH; i++)
        [output appendFormat:@"%02x", sha256Buffer[i]];

    return output;
}
@end

@interface AppDelegate : NSObject <NSApplicationDelegate> {
@public
    bool isPlaying;
    const char *title;
    const char *artist;
    const char *album;
    const void *albumArtwork;
    size_t albumArtworkLength;
    const char *albumArtworkChecksum;
    double timestamp;
    double duration;
    double elapsedTime;
}
@property dispatch_queue_t queue;
@end

@implementation AppDelegate

- (instancetype)init {
    self = [super init];
    [NSNotificationCenter.defaultCenter addObserver:self
                                           selector:@selector(appDidChange:)
                                               name:kMRMediaRemoteNowPlayingApplicationDidChangeNotification
                                             object:nil];
    [NSNotificationCenter.defaultCenter addObserver:self
                                           selector:@selector(infoDidChange:)
                                               name:kMRMediaRemoteNowPlayingInfoDidChangeNotification
                                             object:nil];
    [NSNotificationCenter.defaultCenter addObserver:self
                                           selector:@selector(isPlayingDidChange:)
                                               name:kMRMediaRemoteNowPlayingApplicationIsPlayingDidChangeNotification
                                             object:nil];
    self.queue = dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_HIGH, 0);
    MRMediaRemoteRegisterForNowPlayingNotifications(self.queue);

    return self;
}

- (void)applicationDidFinishLaunching:(NSNotification *)aNotification
{
  nowplaying_ready();
}

- (void)applicationWillTerminate:(NSNotification *)aNotification
{
  nowplaying_on_exit();
}

- (void)dealloc {
    [NSNotificationCenter.defaultCenter removeObserver:self];
    MRMediaRemoteUnregisterForNowPlayingNotifications();
}

- (void)appDidChange:(NSNotification *)notification {
    NSString *name = [notification.userInfo objectForKey:kMRMediaRemoteNowPlayingApplicationDisplayNameUserInfoKey] ;
    onPlayerChange();
}

- (void)infoDidChange:(NSNotification *)notification {
    onInfoChange();
}

- (void)isPlayingDidChange:(NSNotification *)notification {
    onStatusChange();
}

- (bool)isPlaying {
    dispatch_group_t g = dispatch_group_create();
    dispatch_group_enter(g);
    MRMediaRemoteGetNowPlayingApplicationIsPlaying(self.queue, ^(BOOL playing) {
        self->isPlaying = playing;
        dispatch_group_leave(g);
    });
    dispatch_group_wait(g, DISPATCH_TIME_FOREVER);
    return self->isPlaying;
}

- (void)getMetadata {
    dispatch_group_t g = dispatch_group_create();
    dispatch_group_enter(g);
    MRMediaRemoteGetNowPlayingInfo(self.queue, ^(NSDictionary *info) {
        if (info != nil) {
            NSString *martist =
            [info objectForKey:kMRMediaRemoteNowPlayingInfoArtist];
            NSString *mtitle = [info objectForKey:kMRMediaRemoteNowPlayingInfoTitle];
            NSString *malbum = [info objectForKey:kMRMediaRemoteNowPlayingInfoAlbum];

            _MRNowPlayingClientProtobuf *client = [[_MRNowPlayingClientProtobuf alloc]
                                                   initWithData:
                                                       [info objectForKey:
                                                        kMRMediaRemoteNowPlayingInfoClientPropertiesData]];
            NSData *mediaRemoteArtwork =
            [info objectForKey:kMRMediaRemoteNowPlayingInfoArtworkData];
            NSString *malbumArtworkChecksum =
            mediaRemoteArtwork == nil ? nil : [mediaRemoteArtwork sha256];

            NSDate *mtimestamp =
            [info objectForKey:kMRMediaRemoteNowPlayingInfoTimestamp];
            NSNumber *mduration =
            [info objectForKey:kMRMediaRemoteNowPlayingInfoDuration];
            self->artist = [martist cStringUsingEncoding:NSUTF8StringEncoding];
            self->title = [mtitle cStringUsingEncoding:NSUTF8StringEncoding];
            self->album = [malbum cStringUsingEncoding:NSUTF8StringEncoding];
            if (mediaRemoteArtwork) {
                self->albumArtwork = [mediaRemoteArtwork bytes];
                self->albumArtworkLength = [mediaRemoteArtwork length];
                self->albumArtworkChecksum =
                [malbumArtworkChecksum cStringUsingEncoding:NSUTF8StringEncoding];
            }
            self->timestamp = [mtimestamp timeIntervalSince1970];
            self->duration = mduration == nil ? 0 : mduration.doubleValue;
            self->elapsedTime = [[info
                                  objectForKey:kMRMediaRemoteNowPlayingInfoElapsedTime] doubleValue];
        }
        dispatch_group_leave(g);
    });
    dispatch_group_wait(g, DISPATCH_TIME_FOREVER);
}

- (void)setElapsedTime:(NSNumber *)elapsed {
    double _elapsed = [elapsed doubleValue];
    self->elapsedTime = _elapsed;
    MRMediaRemoteSetElapsedTime(_elapsed);
}

- (void)playPause {
    MRMediaRemoteSendCommand(MRMediaRemoteCommandTogglePlayPause, nil);
}

- (void)play {
    MRMediaRemoteSendCommand(MRMediaRemoteCommandPlay, nil);
}

- (void)pause {
    MRMediaRemoteSendCommand(MRMediaRemoteCommandPause, nil);
}

- (void)stop {
    MRMediaRemoteSendCommand(MRMediaRemoteCommandStop, nil);
}

- (void)next {
    MRMediaRemoteSendCommand(MRMediaRemoteCommandNextTrack, nil);
}

- (void)previous {
    MRMediaRemoteSendCommand(MRMediaRemoteCommandPreviousTrack, nil);
}

- (void)quit {
    [NSApp terminate:self];
}
@end

AppDelegate *owner;

void registerNowplaying(void) {
    owner = [[AppDelegate alloc] init];
    [[NSApplication sharedApplication] setDelegate:owner];

    // A workaround to avoid crashing on macOS versions before Catalina. Somehow
    // SIGSEGV would happen inside AppKit if [NSApp run] is called from a
    // different function, even if that function is called right after this.
    if (floor(NSAppKitVersionNumber) <= /*NSAppKitVersionNumber10_14*/ 1671) {
        [NSApp run];
    }
}

int nativeLoop(void) {
    if (floor(NSAppKitVersionNumber) > /*NSAppKitVersionNumber10_14*/ 1671) {
        [NSApp run];
    }
    return EXIT_SUCCESS;
}

void runInMainThread(SEL method, id object) {
    [owner performSelectorOnMainThread:method
                            withObject:object
                            waitUntilDone:YES];
}

void quit() { runInMainThread(@selector(quit), nil); }

bool IsPlaying() {
    runInMainThread(@selector(isPlaying), nil);
    return owner->isPlaying;
}

void GetMetadata(struct Metadata *metadata) {
    runInMainThread(@selector(getMetadata), nil);
    if (metadata) {
        metadata->artist = owner->artist;
        metadata->title = owner->title;
        metadata->album = owner->album;
        metadata->albumArtwork = owner->albumArtwork;
        metadata->albumArtworkLength = owner->albumArtworkLength;
        metadata->albumArtworkChecksum = owner->albumArtworkChecksum;
        metadata->timestamp = owner->timestamp;
        metadata->duration = owner->duration;
        metadata->elapsedTime = owner->elapsedTime;
    }
}

void PlayPause() { runInMainThread(@selector(playPause), nil); }

void Play() { runInMainThread(@selector(play), nil); }

void Pause() { runInMainThread(@selector(pause), nil); }

void Stop() { runInMainThread(@selector(stop), nil); }

void Next() { runInMainThread(@selector(next), nil); }

void Previous() { runInMainThread(@selector(previous), nil); }

void SetElapsedTime(double elapsedTime) {
    NSNumber *elapsed = [NSNumber numberWithDouble:elapsedTime];
    runInMainThread(@selector(setElapsedTime:), (id)elapsed);
}

// int main(int argc, const char * argv[]) {
//     registerNowplaying();
//     nativeLoop();
//     return 0;
// }
