#import <Cocoa/Cocoa.h>
#import <Foundation/Foundation.h>
#import <CommonCrypto/CommonDigest.h>
#import <PrivateMediaRemote/PrivateMediaRemote.h>
#import "nowplaying.h"


@interface NSData (NSData_MD5)
- (NSString *)md5;
@end

@implementation NSData (NSData_MD5)
- (NSString *)md5 {
    // Create byte array of unsigned chars
    unsigned char md5Buffer[CC_MD5_DIGEST_LENGTH];

    // Create 16 byte MD5 hash value, store in buffer
    CC_MD5(self.bytes, (unsigned int)self.length, md5Buffer);

    // Convert unsigned char buffer to NSString of hex values
    NSMutableString *output = [NSMutableString stringWithCapacity:CC_MD5_DIGEST_LENGTH * 2];
    for(int i = 0; i < CC_MD5_DIGEST_LENGTH; i++)
        [output appendFormat:@"%02x",md5Buffer[i]];

    return output;
}
@end

//@interface Metadata : NSObject
//
//{
//    @public
//    bool isPlaying;
//    NSString *title;
//    NSString *artist;
//    NSString *album;
//    NSImage *albumArtwork;
//    NSString *albumArtworkChecksum;
//    NSDate *timestamp;
//    double duration;
//    double elapsedTime;
//}
//
//-(void)  initWithPlaying:(bool)aIsPlaying
//               withTitle:(const char*)aTitle
//              withArtist:(const char*)aArtist
//               withAlbum:(const char*)aAlbum
//        withAlbumArtwork:(const void*)aAlbumArtwork
//  withAlbumArtworkLength:(int)aAlbumArtworkLength
//withAlbumArtworkChecksum:(const char*)aAlbumArtworkChecksum
//           withTimestamp:(long int)aTimestamp
//            withDuration:(double)aDuration
//         withElapsedTime:(double)aElapsedTime;
//
//@end
//
//@implementation Metadata
//
//
//-(void)  initWithPlaying:(bool)aIsPlaying
//               withTitle:(const char*)aTitle
//              withArtist:(const char*)aArtist
//               withAlbum:(const char*)aAlbum
//        withAlbumArtwork:(const void*)aAlbumArtwork
//  withAlbumArtworkLength:(int)aAlbumArtworkLength
//withAlbumArtworkChecksum:(const char*)aAlbumArtworkChecksum
//           withTimestamp:(long int)aTimestamp
//            withDuration:(double)aDuration
//         withElapsedTime:(double)aElapsedTime {
//    isPlaying = aIsPlaying;
//    title = [NSString stringWithCString:aTitle encoding:NSUTF8StringEncoding];
//    album = [NSString stringWithCString:aAlbum encoding:NSUTF8StringEncoding];
//    NSData *artworkData = [[NSData alloc] initWithBytes:aAlbumArtwork length:aAlbumArtworkLength];
//    albumArtwork = [[NSImage alloc] initWithData:artworkData];
//    albumArtworkChecksum = [NSString stringWithCString:aAlbumArtworkChecksum encoding:NSUTF8StringEncoding];
//    timestamp = [[NSDate alloc] initWithTimeIntervalSince1970:aTimestamp];
//}
//
//@end

@interface AppDelegate: NSObject <NSApplicationDelegate>
-(void)getMetadata:(struct Metadata *)metadata;
-(void)togglePlayPause;
-(void)play;
-(void)pause;
-(void)next;
-(void)previous;
-(void)setElapsedTime:(double)elapsedTime;
@end

@implementation AppDelegate

-(void)getMetadata:(struct Metadata *)metadata {
    dispatch_queue_t queue = dispatch_get_main_queue();
    MRMediaRemoteGetNowPlayingApplicationIsPlaying(queue, ^(BOOL isPlaying) {
        if (metadata) {
            metadata->isPlaying = isPlaying;
        }
    });
    MRMediaRemoteGetNowPlayingInfo(queue, ^(NSDictionary *info) {
        if (info != nil) {
            NSString *artist = [info objectForKey:kMRMediaRemoteNowPlayingInfoArtist];
            NSString *title = [info objectForKey:kMRMediaRemoteNowPlayingInfoTitle];
            NSString *album = [info objectForKey:kMRMediaRemoteNowPlayingInfoAlbum];

            _MRNowPlayingClientProtobuf *client = [[_MRNowPlayingClientProtobuf alloc] initWithData:[info objectForKey:kMRMediaRemoteNowPlayingInfoClientPropertiesData]];
            NSData *mediaRemoteArtwork = [info objectForKey:kMRMediaRemoteNowPlayingInfoArtworkData];
            NSString *albumArtworkChecksum = mediaRemoteArtwork == nil ? nil : [mediaRemoteArtwork md5];

            NSDate *timestamp = [info objectForKey:kMRMediaRemoteNowPlayingInfoTimestamp];
            NSNumber *duration = [info objectForKey:kMRMediaRemoteNowPlayingInfoDuration];
            if (metadata) {
                metadata->artist = [artist cStringUsingEncoding:NSUTF8StringEncoding];
                metadata->title = [title cStringUsingEncoding:NSUTF8StringEncoding];
                metadata->album = [album cStringUsingEncoding:NSUTF8StringEncoding];
                if (mediaRemoteArtwork) {
                    metadata->albumArtwork = [mediaRemoteArtwork bytes];
                    metadata->albumArtworkLength = [mediaRemoteArtwork length];
                    metadata->albumArtworkChecksum = [albumArtworkChecksum cStringUsingEncoding:NSUTF8StringEncoding];
                }
                metadata->timestamp = [timestamp timeIntervalSince1970];
                metadata->duration = duration == nil ? 0 : duration.doubleValue;
                metadata->elapsedTime = [[info objectForKey:kMRMediaRemoteNowPlayingInfoElapsedTime] doubleValue];
            }
        }
    });
}

- (void)setElapsedTime:(double)elapsedTime {
    MRMediaRemoteSetElapsedTime(elapsedTime);
}

- (void) togglePlayPause {
    MRMediaRemoteSendCommand(MRMediaRemoteCommandTogglePlayPause, nil);
}

- (void) play {
    MRMediaRemoteSendCommand(MRMediaRemoteCommandPlay, nil);
}

- (void) pause {
    MRMediaRemoteSendCommand(MRMediaRemoteCommandPause, nil);
}

- (void) next {
    MRMediaRemoteSendCommand(MRMediaRemoteCommandNextTrack, nil);
}

- (void) previous {
    MRMediaRemoteSendCommand(MRMediaRemoteCommandPreviousTrack, nil);
}

- (void)applicationDidFinishLaunching:(NSNotification *)aNotification
{
    nowplaying_ready();
}

- (void)applicationWillTerminate:(NSNotification *)aNotification
{
  nowplaying_on_exit();
}

- (void) quit
{
  [NSApp terminate:self];
}
@end

bool internalLoop = false;
AppDelegate *owner;

void setInternalLoop(bool i) {
    internalLoop = i;
}

void registerNowplaying(void) {
  if (!internalLoop) { // with an external loop we don't take ownership of the app
    return;
  }

  owner = [[AppDelegate alloc] init];
  [[NSApplication sharedApplication] setDelegate:owner];

  // A workaround to avoid crashing on macOS versions before Catalina. Somehow
  // SIGSEGV would happen inside AppKit if [NSApp run] is called from a
  // different function, even if that function is called right after this.
  if (floor(NSAppKitVersionNumber) <= /*NSAppKitVersionNumber10_14*/ 1671){
    [NSApp run];
  }
}

void nativeEnd(void) {
    nowplaying_on_exit();
}

int nativeLoop(void) {
  if (floor(NSAppKitVersionNumber) > /*NSAppKitVersionNumber10_14*/ 1671){
    [NSApp run];
  }
  return EXIT_SUCCESS;
}

void nativeStart(void) {
  owner = [[AppDelegate alloc] init];

  NSNotification *launched = [NSNotification notificationWithName:NSApplicationDidFinishLaunchingNotification
                                                        object:[NSApplication sharedApplication]];
  [owner applicationDidFinishLaunching:launched];
}

void runInMainThread(SEL method, id object) {
  [owner
    performSelectorOnMainThread:method
                     withObject:object
                  waitUntilDone: YES];
}

void quit() {
  runInMainThread(@selector(quit), nil);
}

int main(int argc, const char * argv[]) {
    NSBundle *privateFramework = [[NSBundle alloc] initWithPath:@"/System/Library/PrivateFrameworks/MediaRemote.framework"];
    [privateFramework load];
    NSLog(@"Hello, World\n");
    [NSThread sleepForTimeInterval:3.0f];
    setInternalLoop(true);
    registerNowplaying();
    nativeLoop();
    return 0;
}
