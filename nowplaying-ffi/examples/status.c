/*
 * Prints the state of the current player. It only reads, and sends no
 * command to the player.
 */

#include <inttypes.h>
#include <stdio.h>

#include "nowplaying.h"

static const char *text(const char *s) { return s ? s : "-"; }

static const char *playback(NowPlayingPlayback p) {
  switch (p) {
  case NOWPLAYING_PLAYBACK_PLAYING:
    return "playing";
  case NOWPLAYING_PLAYBACK_PAUSED:
    return "paused";
  case NOWPLAYING_PLAYBACK_STOPPED:
    return "stopped";
  default:
    return "unknown";
  }
}

static void print_time(const char *label, bool has, uint64_t us) {
  if (has) {
    uint64_t s = us / 1000000;
    printf("%-13s %" PRIu64 ":%02" PRIu64 "\n", label, s / 60, s % 60);
  } else {
    printf("%-13s -\n", label);
  }
}

static int fail(const char *what, NowPlayingResult result) {
  const char *message = nowplaying_last_error();
  fprintf(stderr, "%s: error %d: %s\n", what, (int)result, text(message));
  return 1;
}

int main(void) {
  static const struct {
    NowPlayingCapabilities bit;
    const char *name;
  } capabilities[] = {
      {NOWPLAYING_CAN_PLAY, "play"},     {NOWPLAYING_CAN_PAUSE, "pause"},
      {NOWPLAYING_CAN_TOGGLE, "toggle"}, {NOWPLAYING_CAN_STOP, "stop"},
      {NOWPLAYING_CAN_NEXT, "next"},     {NOWPLAYING_CAN_PREVIOUS, "previous"},
      {NOWPLAYING_CAN_SEEK, "seek"},
  };
  NowPlayingClient *client = NULL;
  NowPlayingPlayer *player = NULL;
  NowPlayingStatus *status = NULL;
  NowPlayingResult result;
  bool current = false;
  int code = 0;
  size_t i;

  printf("nowplaying %s\n", nowplaying_version());

  result = nowplaying_client_new(&client);
  if (result != NOWPLAYING_OK)
    return fail("nowplaying_client_new", result);

  result = nowplaying_client_current(client, &player);
  if (result != NOWPLAYING_OK) {
    code = fail("nowplaying_client_current", result);
    goto done;
  }
  if (player == NULL) {
    printf("no player\n");
    goto done;
  }

  result = nowplaying_player_status(player, &status);
  if (result != NOWPLAYING_OK) {
    code = fail("nowplaying_player_status", result);
    goto done;
  }

  result = nowplaying_client_is_current(client, player, &current);
  if (result != NOWPLAYING_OK) {
    code = fail("nowplaying_client_is_current", result);
    goto done;
  }

  printf("%-13s %s\n", "id:", nowplaying_player_id(player));
  printf("%-13s %s\n", "current:", current ? "yes" : "no");
  printf("%-13s %s\n", "app:", nowplaying_player_app(player));
  printf("%-13s %s\n", "playback:", playback(status->playback));
  printf("%-13s %s\n", "title:", text(status->metadata->title));
  printf("%-13s %s\n", "artist:", text(status->metadata->artist));
  printf("%-13s %s\n", "album:", text(status->metadata->album));
  print_time("position:", status->has_position, status->position_us);
  print_time("duration:", status->metadata->has_duration,
             status->metadata->duration_us);
  printf("%-13s", "capabilities:");
  for (i = 0; i < sizeof capabilities / sizeof capabilities[0]; i++) {
    if (status->capabilities & capabilities[i].bit)
      printf(" %s", capabilities[i].name);
  }
  printf("\n");

done:
  nowplaying_status_free(status);
  nowplaying_player_free(player);
  nowplaying_client_free(client);
  return code;
}
