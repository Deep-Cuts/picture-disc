# The Rust test of every Python test

The cutover to Rust (docs/rust.md, "The cutover test", part 5; Waybill 02de7cfa,
2026-12-17) asked for a Rust test that checks what each Python test checked. This is
the table: the 384 Python tests of commit 7011453 by file and class, and where each
went. Paths are under `crates/disc/` (`tests/`, or `src/` where none is named);
`retro/` is `crates/retro/src/`. A Rust test that took several Python ones is named by each.

## `tests/test_batch.py`

| Python | Rust | In |
|---|---|---|
| `ScanTest.hashes_each_file_once` | the same name | `tests/batch.rs` |
| `ScanTest.a_line_cut_short_is_read_again` | the same name | `tests/batch.rs` |
| `ScanTest.zips_and_systems` | the same name | `tests/batch.rs` |
| `BatchTest.captures_whats_missing_listed_first` | the same name | `tests/batch.rs` |
| `BatchTest.a_dos_capture_gets_the_dos_dat_list` | the same name | `tests/batch.rs` |
| `BatchTest.a_games_sides_are_captured_as_one` | the same name | `tests/batch.rs` |
| `BatchTest.a_failure_waits_a_week_then_a_month` | the same name | `tests/batch.rs` |
| `BatchTest.what_counts_as_captured` | the same name | `tests/batch.rs` |
| `BatchTest.computers_walk_for_their_length` | the same name | `tests/batch.rs` |
| `BatchTest.a_file_changed_under_it` | the same name | `tests/batch.rs` |
| `BatchTest.a_stop_throws_away_what_was_running` | the same name | `tests/batch.rs` |
| `BatchTest.sigterm_stops_it` | the same name | `tests/batch.rs` |
| `BatchTest.paced_by_cpu` | the same name | `tests/batch.rs` |
| `BatchTest.cost` | the same name | `tests/batch.rs` |
| `CommandTest.scan_and_batch_say_what_they_do` | the same name | `tests/batch.rs` |
| `BatchOnCoresTest.the_test_roms` | the same name | `tests/batch.rs` |
| `AlternateCoreTest.the_systems_that_offer_it_run_it` | the same name | `tests/batch.rs` |
| `AlternateCoreTest.a_core_no_system_offers_is_refused` | the same name | `tests/batch.rs` |

## `tests/test_c64.py`

| Python | Rust | In |
|---|---|---|
| `EnvironmentTest.assets_directory_is_the_system_directory` | the same name | `retro/host.rs` |
| `EnvironmentTest.log_interface` | the same name | `retro/host.rs` |
| `EnvironmentTest.perf_interface_measures_nothing` | the same name | `retro/host.rs` |
| `C64Test.c64_files` | the same name | `tests/systems.rs` |
| `C64Test.vice_leaves_nothing_to_chance` | the same name | `tests/systems.rs` |
| `C64Test.x64_is_an_alternate_with_x64scs_pictures` | the same name | `tests/systems.rs` |
| `C64Test.runs_repeat` | the same name | `tests/systems.rs` |
| `C64Test.its_border_is_read_for_raster_bars` | the same name | `tests/systems.rs` |

## `tests/test_capture.py`

| Python | Rust | In |
|---|---|---|
| `CaptureTest.each_rom_boots_to_native_frames` | the same name | `tests/capture.rs` |
| `CaptureTest.same_dump_same_frames` | the same name | `tests/capture.rs` |
| `CaptureTest.a_press_after_the_state_still_repeats` | the same name | `tests/capture.rs` |
| `CaptureTest.title_screens_show` | the same name | `tests/capture.rs` |

## `tests/test_cores.py`

| Python | Rust | In |
|---|---|---|
| `PinsTest.the_pins_parse` | the same name | `tests/cores.rs` |
| `PinsTest.every_system_runs_a_pinned_core` | the same name | `tests/cores.rs` |
| `PinsTest.no_core_that_forbids_commercial_use` | the same name | `tests/cores.rs` |
| `PinsTest.a_bad_pin_is_refused` | the same name | `tests/cores.rs` |
| `PinsTest.only_patches_that_change_frames_make_another_pin` | the same name | `tests/cores.rs` |
| `RecordTest.the_commit_of_this_very_file` | `test_records` | `tests/cores.rs` |
| `RecordTest.a_recipe_names_the_patches_in_the_core` | `test_records` | `tests/cores.rs` |
| `RecordTest.no_record_no_commit` | `test_records` | `tests/cores.rs` |
| `RecordTest.a_record_of_another_build_is_ignored` | `test_records` | `tests/cores.rs` |
| `PinnedFramesTest.pinned_cores_make_the_pinned_frames` | the same name | `tests/capture.rs` |
| `PinnedFramesTest.pinned_cores_pick_the_pinned_takes` | the same name | `tests/capture.rs` |
| `PinnedFramesTest.pinned_cores_walk_to_the_pinned_takes` | `pinned_fuse_walks_and_scripts_the_spectrum_games`, `says_who_walks_to_its_fixture`, `block_drop_walks_to_its_fixture`, `senet_walks_to_its_fixture`, `zzt_walks_to_its_fixture`, `smiley_walks_to_its_fixture`, `mistral_walks_to_its_fixture`, `zmiy_walks_to_its_fixture` | `tests/capture.rs` |
| `PinnedFramesTest.pinned_cores_walk_the_made_up_c64_game` | `pinned_cores_walk_the_made_up_c64_game` | `tests/capture.rs` |
| `PinnedFramesTest.the_fast_c64_walks_the_made_up_game_and_repeats` | `the_fast_c64_walks_the_made_up_game_and_repeats` | `tests/capture.rs` |
| `PinnedFramesTest.c64_runs_repeat_after_a_key_press` | the same name | `tests/capture.rs` |
| `PinnedFramesTest.the_dos_clock_is_pinned` | `the_dos_clock_is_pinned` | `tests/capture.rs` |
| `PinnedFramesTest.dos_disk_images_and_confs` | `dos_runs_from_cd_images`, `dos_runs_from_floppies`, `dos_runs_by_a_games_conf` | `tests/capture.rs` |
| `PinnedFramesTest.dos_cd_over_the_memory_cap` | `a_dos_cd_over_the_memory_cap` | `tests/capture.rs` |

## `tests/test_dos.py`

| Python | Rust | In |
|---|---|---|
| `FilesTest.canonical` | `canonical` | `tests/dos.rs` |
| `FilesTest.one_hash_however_packed` | `one_hash_however_packed` | `tests/dos.rs` |
| `FilesTest.dosz_is_stored_and_dated` | `a_dosz_is_stored_and_dated` | `tests/dos.rs` |
| `FilesTest.manifest` | `the_manifest` | `tests/dos.rs` |
| `FilesTest.library` | `the_library_reads_dos_games` | `tests/dos.rs` |
| `NamedTest.a_scan_keeps_the_programs` | `a_scan_keeps_the_programs` | `tests/dos.rs` |
| `StartTest.programs` | `programs` | `tests/dos.rs` |
| `StartTest.a_batch_that_runs_the_rest` | `choosing` | `tests/dos.rs` |
| `StartTest.nearest_named_and_launchers` | `choosing` | `tests/dos.rs` |
| `StartTest.dos_dat_names_the_start` | `dos_dat_names_the_start` | `tests/dos.rs` |
| `StartTest.start` | `the_start` | `tests/dos.rs` |
| `StartTest.launch` | `the_launch` | `tests/dos.rs` |
| `StartTest.autoexec` | `an_autoexec_that_runs_something` | `tests/dos.rs` |
| `StartTest.clock` | `the_clock` | `tests/dos.rs` |
| `ImagesTest.iso_and_raw_track` | `an_iso_and_a_raw_track` | `tests/dos.rs` |
| `ImagesTest.cue` | `a_cue` | `tests/dos.rs` |
| `ImagesTest.floppy` | `a_floppys_files` | `tests/dos.rs` |
| `ImagesTest.a_program_on_the_cd` | `a_program_on_the_cd` | `tests/dos.rs` |
| `ImagesTest.the_games_own_files_first` | `the_games_own_files_first` | `tests/dos.rs` |
| `ImagesTest.a_floppy` | `a_floppy_and_a_booter` | `tests/dos.rs` |
| `ImagesTest.a_script_names_a_drive` | `a_script_names_a_drive` | `tests/dos.rs` |
| `ImagesTest.an_unreadable_image_is_still_mounted` | `an_unreadable_image_is_still_mounted` | `tests/dos.rs` |
| `ImagesTest.the_library_reads_images` | `the_library_reads_images` | `tests/dos.rs` |
| `OnDiskTest.on_disk` | `on_disk` | `tests/dos.rs` |
| `OnDiskTest.a_folder_with_a_big_image` | `a_folder_with_a_big_image` | `tests/dos.rs` |
| `OnDiskTest.an_image_alone_and_a_raw_track` | `an_image_alone_and_a_raw_track` | `tests/dos.rs` |
| `OnDiskTest.a_zip` | `a_zips_big_members` | `tests/dos.rs` |
| `OnDiskTest.limits` | `the_limits` | `tests/dos.rs` |
| `DpmiTest.djgpp` | `the_folders_that_want_a_dpmi_host` | `tests/dos.rs` |
| `DpmiTest.folders` | `the_folders_that_want_a_dpmi_host` | `tests/dos.rs` |
| `DpmiTest.launch_adds_it` | `the_launch_adds_the_host` | `tests/dos.rs` |
| `DpmiTest.the_host_in_the_cores_folder` | `mistral_without_its_host_runs_as_mistral` | `tests/dos.rs` |
| `DpmiTest.mistral_without_its_host_runs_as_mistral` | `mistral_without_its_host_runs_as_mistral` | `tests/dos.rs` |
| `TextTest.reads_the_prompt` | `reads_the_prompt` | `tests/dos.rs` |
| `TextTest.a_framed_page_of_words_is_text` | `reads_the_prompt`, `test_heights` | `tests/dos.rs`, `dos/text.rs` |
| `TextTest.a_picture_is_not` | `a_picture_is_not_text` | `tests/dos.rs` |
| `TextTest.what_changed` | `what_changed` | `tests/dos.rs` |
| `TextTest.heights` | the same name | `dos/text.rs` |
| `WalkTest.sound_card_menu` | `menus_and_questions` | `tests/dos.rs` |
| `WalkTest.keyed_words` | `menus_and_questions` | `tests/dos.rs` |
| `WalkTest.menus_take_return` | `menus_and_questions` | `tests/dos.rs` |
| `WalkTest.the_prompt_is_the_machine` | `the_prompt_is_the_machine` | `tests/dos.rs` |
| `BatchTest.a_script_without_presses_is_walked` | `a_script_without_presses_is_walked` | `tests/dos.rs` |
| `RunTest.system` | `the_system` | `tests/dos.rs` |
| `RunTest.errors` | `a_game_that_never_ran` | `run.rs` |
| `RunTest.save_reloads` | `with_reload_a_state_is_restored_as_soon_as_it_is_saved` | `retro/core.rs` |
| `RunTest.the_pinned_clock_runs_with_the_frames` | `the_pinned_clock_runs_with_the_frames` | `retro/core.rs` |
| `RunTest.got_slots` | `not_elf`, `libc_imports` | `retro/clock.rs` |
| `RunTest.restore_revives` | `a_state_that_wont_restore_is_tried_again_after_a_reset` | `retro/core.rs` |
| `GoesOnTest.a_snake_turned_goes_on` | `a_snake_turned_goes_on` | `tests/dos.rs` |
| `GoesOnTest.a_menus_bar_stays_where_it_was_left` | `a_menus_bar_stays_where_it_was_left` | `tests/dos.rs` |

## `tests/test_frames.py`

| Python | Rust | In |
|---|---|---|
| `ConvertTest.xrgb8888_ignores_the_x_byte_and_the_pitch` | the same name | `pixels.rs` |
| `ConvertTest.rgb565` | the same name | `pixels.rs` |
| `ConvertTest.0rgb1555` | the same name | `pixels.rs` |
| `ConvertTest.unknown_format` | the same name | `pixels.rs` |
| `GreysTest.gambatte_greys_snap_to_libretros` | the same name | `pixels.rs` |
| `GreysTest.colour_screens_are_left_alone` | the same name | `pixels.rs` |
| `GreysTest.gbc_white_is_not_a_grey` | the same name | `pixels.rs` |
| `MeasuresTest.blank` | the same name | `pixels.rs` |
| `MeasuresTest.detail_and_colours` | the same name | `pixels.rs` |
| `MeasuresTest.blank_by_cells` | the same name | `pixels.rs` |
| `MeasuresTest.diff_against_the_previous_sample` | the same name | `pixels.rs` |
| `TakeIdTest.is_the_hash_of_size_and_rgb` | the same name | `pixels.rs` |
| `TakeIdTest.shape_and_pixels_matter` | the same name | `pixels.rs` |
| `PngTest.indexed_depths` | the same name | `pixels.rs` |
| `PngTest.rgb_past_256_colours` | the same name | `pixels.rs` |
| `PngTest.no_comment` | the same name | `pixels.rs` |
| `PngTest.size_mismatch` | the same name | `pixels.rs` |
| `PngTest.credit` | the same name | `pixels.rs` |
| `PngTest.small_like_libretros` | the same name | `pixels.rs` |
| `VariableTest.first_value_is_the_default` | `variables` | `retro/host.rs` |
| `TextPageTest.a_page_of_words_is_text` | the same name | `pixels.rs` |
| `TextPageTest.text_off_the_tile_grid_lines_up` | the same name | `pixels.rs` |
| `TextPageTest.a_picture_isnt_text` | the same name | `pixels.rs` |
| `TextPageTest.a_frame_around_the_page_doesnt_count` | the same name | `pixels.rs` |
| `BarsTest.one_colour_and_a_split_are_no_bars` | the same name | `pixels.rs` |
| `BarsTest.bars_rolling_through` | the same name | `pixels.rs` |
| `ScreenTest.a_blinking_cursor_stays_the_same_screen` | the same name | `pixels.rs` |
| `ScreenTest.another_screen_is_far` | the same name | `pixels.rs` |

## `tests/test_library.py`

| Python | Rust | In |
|---|---|---|
| `ReadTest.plain_file` | the same name | `tests/library.rs` |
| `ReadTest.zip_is_hashed_by_its_game` | the same name | `tests/library.rs` |
| `ReadTest.zip_with_two_games` | the same name | `tests/library.rs` |
| `ReadTest.unknown_extension_needs_a_system` | the same name | `tests/library.rs` |
| `ReadTest.limits` | the same name | `tests/library.rs` |
| `ReadTest.missing_and_bad_zip` | the same name | `tests/library.rs` |
| `ReadTest.a_playlist_of_disks` | the same name | `tests/library.rs` |
| `SidesTest.side_of` | `sides` | `library.rs` |
| `SidesTest.sets` | `sides` | `library.rs` |
| `DiscTest.first_data_track` | `cue_sheets` | `images.rs` |
| `DiscTest.a_cue_is_keyed_by_its_first_data_track` | the same name | `tests/library.rs` |
| `DiscTest.a_dos_cd_has_one_key_however_it_comes` | `a_dos_cd_has_one_key_however_it_comes` | `tests/dos.rs` |
| `DiscTest.a_scan_reads_a_disc_once` | `a_scan_reads_a_disc_once` | `tests/dos.rs` |
| `DiscTest.a_file_it_may_not_open_is_reported_and_tried_again` | the same name | `tests/library.rs` |
| `DiscTest.dos_hashes_from_before_disc_keys_are_read_again` | `dos_hashes_from_before_disc_keys_are_read_again` | `tests/dos.rs` |

## `tests/test_lists.py`

| Python | Rust | In |
|---|---|---|
| `ListsTest.sha1s_only` | the same name | `tests/lists.rs` |
| `ListsTest.blob_sha_is_gits` | the same name | `tests/lists.rs` |
| `ListsTest.update_fetches_only_what_moved` | the same name | `tests/lists.rs` |
| `ListsTest.a_dat_that_isnt_the_listed_one_is_refused` | the same name | `tests/lists.rs` |
| `ListsTest.first_list_wins_and_headerless` | the same name | `tests/lists.rs` |
| `ListsTest.a_game_boy_dump_is_found_in_either_game_boys_list` | the same name | `tests/lists.rs` |
| `ProgramsTest.program_keys` | the same name | `tests/lists.rs` |
| `ProgramsTest.update_and_lookup` | the same name | `tests/lists.rs` |
| `ProgramsTest.the_test_games` | the same name | `tests/lists.rs` |

## `tests/test_pick.py`

| Python | Rust | In |
|---|---|---|
| `FixtureTest.each_fixture_picks_what_it_did` | `each_fixture_picks_and_keeps_what_test_pick_says`, `each_fixture_picks_what_it_recorded` | `tests/pick.rs` |
| `FixtureTest.each_fixture_keeps_its_takes` | `each_fixture_picks_and_keeps_what_test_pick_says`, `each_fixture_picks_what_it_recorded` | `tests/pick.rs` |
| `FixtureTest.up_to_two_titles_and_four_gameplay_takes` | `up_to_two_titles_and_four_gameplay_takes` | `tests/pick.rs` |
| `FixtureTest.a_known_bad_screen_is_turned_down` | `a_known_bad_screen_is_turned_down` | `tests/pick.rs` |
| `FixtureTest.a_crack_intro_is_never_kept_as_a_title` | `a_crack_intro_is_never_kept_as_a_title` | `tests/pick.rs` |
| `FixtureTest.a_story_panel_doesnt_answer_the_pad` | `a_story_panel_doesnt_answer_the_pad` | `tests/pick.rs` |
| `FixtureTest.the_city_behind_the_logo_isnt_gameplay` | `the_city_behind_the_logo_isnt_gameplay` | `tests/pick.rs` |
| `FixtureTest.a_puzzle_comes_through_the_still_fallback` | `a_puzzle_comes_through_the_still_fallback` | `tests/pick.rs` |
| `FixtureTest.an_answer_the_fixture_lacks_fails_loudly` | `an_answer_the_fixture_lacks_fails_loudly` | `tests/pick.rs` |
| `FixtureTest.pack_round_trips` | `pack_round_trips` | `tests/pick.rs` |
| `FixtureTest.pack_round_trips_signatures_of_two_sizes` | `pack_round_trips_signatures_of_two_sizes` | `tests/pick.rs` |
| `ProbeTest.a_skipped_logo_isnt_the_title` | the same name | `probe.rs` |
| `ProbeTest.an_intro_skipped_to_a_title_that_sparkles_isnt_the_title` | the same name | `probe.rs` |
| `ProbeTest.a_screen_is_poked_again_only_after_the_press_that_showed_it` | the same name | `probe.rs` |
| `ProbeTest.start_that_never_acts_falls_back_to_the_still_title` | the same name | `probe.rs` |
| `ProbeTest.play_that_loads_by_itself_has_the_menu_before_it_for_title` | the same name | `probe.rs` |
| `CandidateTest.rules` | the same name | `takes.rs` |
| `CandidateTest.logo_is_the_fixed_part_less_the_background` | the same name | `takes.rs` |
| `CandidateTest.a_frame_round_the_screen_isnt_the_logo` | the same name | `takes.rs` |
| `CandidateTest.a_blink_now_and_then_holds_still` | the same name | `takes.rs` |
| `CandidateTest.still_title_takes_the_longest_detailed_screen` | the same name | `takes.rs` |
| `PolicyTest.a_frozen_page_gets_a_then_start` | the same name | `play.rs` |
| `PolicyTest.a_page_that_answers_a_gets_no_start` | the same name | `play.rs` |
| `PolicyTest.slow_play_is_not_still` | the same name | `play.rs` |
| `WalkPickTest.play_after_an_intro_and_a_title` | the same name | `tests/pick.rs` |
| `WalkPickTest.an_animated_title_it_cant_leave_is_the_title_and_not_play` | the same name | `tests/pick.rs` |
| `WalkPickTest.a_title_moving_all_over_still_doesnt_answer` | the same name | `tests/pick.rs` |

## `tests/test_publish.py`

| Python | Rust | In |
|---|---|---|
| `PublishTest.frames_manifest_and_verdicts_in_masters` | the same name | `tests/review.rs` |
| `PublishTest.again_changes_nothing` | the same name | `tests/review.rs` |
| `PublishTest.zx_is_zxspectrum_in_masters` | the same name | `tests/review.rs` |
| `PublishTest.removes_what_no_longer_passes` | the same name | `tests/review.rs` |
| `PublishTest.only_the_systems_asked_for` | the same name | `tests/review.rs` |
| `PublishTest.a_dos_game_named_by_its_program` | the same name | `tests/review.rs` |
| `PublishTest.a_dos_game_withdrawn_by_its_program` | the same name | `tests/review.rs` |
| `PublishTest.refuses_what_may_not_go_in` | the same name | `tests/review.rs` |
| `PublishTest.each_take_names_the_recipe_that_reaches_it` | the same name | `tests/review.rs` |
| `PublishTest.withdrawn_by_dump_and_headerless_sha1` | the same name | `tests/review.rs` |
| `PublishTest.other_kinds_and_systems_leave_frames_alone` | the same name | `tests/review.rs` |
| `PublishTest.best_first_and_a_reject_brought_back` | the same name | `tests/review.rs` |
| `PublishTest.needs_the_fair_use_framing` | the same name | `tests/review.rs` |
| `PublishTest.needs_masters` | the same name | `tests/review.rs` |
| `PublishTest.a_bad_log_stops_it` | the same name | `tests/review.rs` |
| `PublishTest.own_takes_unlisted_and_unreviewed_and_leaves_masters_alone` | the same name | `tests/review.rs` |
| `PublishTest.cli` | the same name | `tests/review.rs` |
| `PublishTest.masters_check_passes` | the same name | `tests/review.rs` |
| `TakedownTest.every_dump_of_a_game` | the same name | `tests/review.rs` |
| `TakedownTest.no_match_suggests` | the same name | `tests/review.rs` |
| `TakedownTest.a_spectrum_line_names_liner_notes_id` | the same name | `tests/review.rs` |
| `TakedownTest.log_parses_and_checks` | the same name | `tests/review.rs` |
| `TakedownTest.the_command_checks_a_log` | the same name | `tests/review.rs` |
| `DosTakedownTest.every_program_of_a_game` | the same name | `tests/review.rs` |
| `DosTakedownTest.no_program_suggests` | the same name | `tests/review.rs` |
| `DosTakedownTest.a_program_line_only_for_dos` | the same name | `tests/review.rs` |
| `DosTakedownTest.the_command_reads_dos_dat` | the same name | `tests/review.rs` |
| `DosTakedownTest.fetch_takes_dos_dat` | the same name | `tests/review.rs` |
| `SystemIdsTest.liner_notes_ids` | the same name | `tests/review.rs` |

## `tests/test_run.py`

| Python | Rust | In |
|---|---|---|
| `SuperviseTest.limits_take_in_the_child` | the same name | `tests/run.rs` |
| `SuperviseTest.a_crash_costs_one_dump` | the same name | `tests/run.rs` |
| `SuperviseTest.cpu_limit` | the same name | `tests/run.rs` |
| `SuperviseTest.memory_limit` | the same name | `tests/run.rs` |
| `SuperviseTest.states_past_the_memory_limit` | the same name | `tests/run.rs` |
| `SuperviseTest.timeout` | the same name | `tests/run.rs` |
| `SuperviseTest.no_report` | the same name | `tests/run.rs` |
| `SpillTest.small_states_stay_and_big_ones_come_back` | `small_stays_big_spills` | `retro/spill.rs` |
| `ChildTest.not_a_core` | the same name | `tests/run.rs` |
| `ChildTest.dos_dat_list_reaches_the_child` | the same name | `tests/run.rs` |
| `ChildTest.unreadable_dump` | the same name | `tests/run.rs` |
| `ChildTest.core_output_stays_off_the_report` | the same name | `tests/run.rs` |
| `RecipeTest.id_is_canonical` | the same name | `tests/run.rs` |
| `AgainTest.takes_that_agree` | the same name | `tests/run.rs` |
| `AgainTest.a_take_that_drifts_is_kept_and_marked` | the same name | `tests/run.rs` |
| `AgainTest.a_second_run_that_fails_says_so` | the same name | `tests/run.rs` |
| `AgainTest.nothing_kept_nothing_to_check` | the same name | `tests/run.rs` |

## `tests/test_script.py`

| Python | Rust | In |
|---|---|---|
| `ScriptTest.reads_options_and_inputs` | the same name | `tests/run.rs` |
| `ScriptTest.no_script` | the same name | `tests/run.rs` |
| `ScriptTest.held_frames` | the same name | `tests/run.rs` |
| `ScriptTest.bad_scripts_fail` | the same name | `tests/run.rs` |
| `ScriptTest.every_pad_button_has_a_name` | the same name | `tests/run.rs` |
| `StateCheckTest.a_press_inside_the_window_is_held_again` | the same name | `tests/run.rs` |

## `tests/test_sheet.py`

| Python | Rust | In |
|---|---|---|
| `SheetTest.the_page_holds_each_dump_kept_first_then_its_rejects_best_first` | the same name | `tests/review.rs` |
| `SheetTest.frames_are_named_from_where_the_page_is` | the same name | `tests/review.rs` |
| `SheetTest.the_page_script_parses` | the same name | `tests/review.rs` |
| `SheetTest.a_sample_is_that_many_dumps_and_the_same_for_a_seed` | the same name | `tests/review.rs` |
| `SheetTest.the_page_opens_with_the_marks_so_far` | the same name | `tests/review.rs` |
| `SheetTest.import_replaces_the_marks_on_the_dumps_the_sheet_showed` | the same name | `tests/review.rs` |
| `SheetTest.import_refuses_a_file_that_contradicts_itself` | the same name | `tests/review.rs` |
| `SheetTest.a_boot_mark_adds_its_screen_when_asked` | the same name | `tests/review.rs` |
| `SheetTest.an_empty_work_folder_says_so` | the same name | `tests/review.rs` |
| `CheckTest.the_lists_own_check` | the same name | `tests/review.rs` |
| `RankedTest.verdicts_rerank_best_first_bad_out_none_clears_a_kind` | the same name | `tests/review.rs` |

## `tests/test_systems.py`

| Python | Rust | In |
|---|---|---|
| `SystemsTest.excluded_systems_have_no_core` | the same name | `tests/systems.rs` |
| `SystemsTest.ids_are_short_and_plain` | the same name | `tests/systems.rs` |
| `SystemsTest.each_extension_names_one_system` | the same name | `tests/systems.rs` |
| `SystemsTest.two_kinds_of_tape` | the same name | `tests/systems.rs` |
| `SystemsTest.pinned_options` | the same name | `tests/systems.rs` |
| `SystemsTest.by_extension` | the same name | `tests/systems.rs` |

## `tests/test_takes.py`

| Python | Rust | In |
|---|---|---|
| `JudgeTest.a_good_frame_of_play_passes` | `judges_from_the_facts` | `takes.rs` |
| `JudgeTest.each_rule` | `each_rule` | `takes.rs` |
| `JudgeTest.a_sparse_screen_is_not_blank` | `judges_from_the_facts` | `takes.rs` |
| `JudgeTest.play_that_stops_moving_after_it` | `play_that_stops_moving_after_it` | `takes.rs` |
| `JudgeTest.the_still_fallback_keeps_still_screens` | `judges_from_the_facts` | `takes.rs` |
| `JudgeTest.play_on_a_board_of_words` | `judges_from_the_facts` | `takes.rs` |
| `JudgeTest.a_title_drawn_in_tiles_is_not_a_page` | `judges_from_the_facts` | `takes.rs` |
| `JudgeTest.a_few_words_are_not_a_page` | `judges_from_the_facts` | `takes.rs` |
| `JudgeTest.titles` | `titles` | `takes.rs` |
| `JudgeTest.a_crack_intro_is_a_wrong_title` | `a_crack_intro_is_a_wrong_title` | `takes.rs` |
| `JudgeTest.reasons_are_one_fixed_list` | the same name | `takes.rs` |
| `ApartTest.counts_only_what_shows` | the same name | `takes.rs` |
| `WalkTest.two_from_one_source_while_the_other_has_more` | the same name | `tests/pick.rs` |
| `WalkTest.close_takes_are_duplicates` | the same name | `tests/pick.rs` |
| `WalkTest.a_frame_that_renders_otherwise_is_unstable_and_the_next_one_goes_up` | the same name | `tests/pick.rs` |
| `WalkTest.a_poke_that_fails_is_a_story_page` | the same name | `tests/pick.rs` |
| `VerdictTest.replay_counts_catches_and_wrong_rejects` | the same name | `tests/review.rs` |
| `VerdictTest.bad_lines_fail` | `lines` | `verdicts.rs` |
| `ScreensFileTest.reads_signatures_and_names` | the same name | `verdicts.rs` |

## `tests/test_verify.py`

| Python | Rust | In |
|---|---|---|
| `RecipeTest.each_take_gets_the_presses_of_its_line` | the same name | `tests/verify.rs` |
| `RecipeTest.a_report_from_before_lines` | the same name | `tests/verify.rs` |
| `RecipeTest.share` | the same name | `tests/verify.rs` |
| `RecipeTest.nothing_that_says_where_the_dump_is` | the same name | `tests/verify.rs` |
| `RecipeTest.parse_an_issue_body` | the same name | `tests/verify.rs` |
| `RecipeTest.problems` | the same name | `tests/verify.rs` |
| `RecipeTest.a_dos_recipe_starts_what_it_started` | the same name | `tests/verify.rs` |
| `VerifyTest.the_takes_go_in` | the same name | `tests/verify.rs` |
| `VerifyTest.what_differed` | the same name | `tests/verify.rs` |
| `VerifyTest.no_copy_waits` | the same name | `tests/verify.rs` |
| `VerifyTest.refused_and_errors` | the same name | `tests/verify.rs` |
| `VerifyTest.a_take_the_capture_here_already_has` | the same name | `tests/verify.rs` |
| `VerifyTest.reviewed_then_published_with_its_credit` | the same name | `tests/verify.rs` |
| `VerifyTest.the_command` | the same name | `tests/verify.rs` |

## `tests/test_walk.py`

| Python | Rust | In |
|---|---|---|
| `WalkTest.no_press_while_the_machine_loads` | the same name | `tests/walk.rs` |
| `WalkTest.a_cartridge_starts_at_once` | the same name | `tests/walk.rs` |
| `WalkTest.waits_out_the_blank_screen_of_a_reset` | the same name | `tests/walk.rs` |
| `WalkTest.a_menu_in_the_machines_blue_is_the_game` | the same name | `tests/walk.rs` |
| `WalkTest.presses_anyway_after_latest` | the same name | `tests/walk.rs` |
| `WalkTest.space_first_on_a_still_title` | the same name | `tests/walk.rs` |
| `WalkTest.moves_on_when_a_press_does_nothing` | the same name | `tests/walk.rs` |
| `WalkTest.starts_over_after_a_press_takes` | the same name | `tests/walk.rs` |
| `WalkTest.patience_on_a_screen_that_never_settles` | the same name | `tests/walk.rs` |
| `WalkTest.most_presses` | the same name | `tests/walk.rs` |
| `WalkTest.a_typed_answer_is_one_press` | the same name | `tests/walk.rs` |
| `WalkTest.presses_read_as_a_script` | the same name | `tests/walk.rs` |
| `WalkTest.waits_out_a_flat_screen` | the same name | `tests/walk.rs` |
| `WalkTest.a_picture_that_never_changes_is_stuck` | the same name | `tests/walk.rs` |
| `WalkTest.running_out_of_presses_isnt_stuck` | the same name | `tests/walk.rs` |
| `WalkTest.not_stuck_on_a_drawn_screen` | the same name | `tests/walk.rs` |
| `WalkTest.what_the_screen_asks_comes_first` | the same name | `tests/walk.rs` |
| `WalkTest.a_typed_answer_is_its_keys_then_return` | the same name | `tests/walk.rs` |
| `WalkTest.a_reworded_text_screen_took` | the same name | `tests/walk.rs` |
| `WalkTest.the_machines_own_text_is_stuck` | the same name | `tests/walk.rs` |
| `WalkTest.a_disk_asked_for_is_swapped_in_then_the_screen_answered` | the same name | `tests/walk.rs` |
| `WalkTest.one_disk_is_never_swapped` | the same name | `tests/walk.rs` |
| `PromptTest.keys_named` | the same name | `tests/walk.rs` |
| `PromptTest.a_key_isnt_read_across_lines` | the same name | `tests/walk.rs` |
| `PromptTest.options_listed_by_function_key_are_left_alone` | the same name | `tests/walk.rs` |
| `PromptTest.yes_or_no` | the same name | `tests/walk.rs` |
| `PromptTest.fire_on_the_port_named` | the same name | `tests/walk.rs` |
| `PromptTest.a_menu_key_in_brackets` | the same name | `tests/walk.rs` |
| `PromptTest.trigger_is_fire` | the same name | `tests/walk.rs` |
| `PromptTest.a_number` | the same name | `tests/walk.rs` |
| `PromptTest.a_name` | the same name | `tests/walk.rs` |
| `PromptTest.a_menu_down_to_its_start` | the same name | `tests/walk.rs` |
| `PromptTest.a_click` | the same name | `tests/walk.rs` |
| `PromptTest.another_disk` | the same name | `tests/walk.rs` |
| `PromptTest.no_disk_asked` | the same name | `tests/walk.rs` |
| `PromptTest.reworded` | the same name | `tests/walk.rs` |
| `ScreenTextTest.reads_the_screen_wherever_it_sits` | the same name | `tests/walk.rs` |
| `ScreenTextTest.a_few_words_moved_right` | the same name | `tests/walk.rs` |
| `ScreenTextTest.a_scroller_is_left_out` | the same name | `tests/walk.rs` |
| `ScreenTextTest.memory_that_only_lines_up_is_not_read` | the same name | `tests/walk.rs` |
| `BootTest.programs_in_directory_order` | `test_d64_programs_in_directory_order` | `tests/walk.rs` |
| `BootTest.a_first_program_that_cant_load_is_passed_over` | the same name | `tests/walk.rs` |
| `BootTest.left_alone` | `test_d64_left_alone` | `tests/walk.rs` |
| `BootTest.no_press_into_what_started_the_dump` | the same name | `tests/walk.rs` |
| `BootTest.disk_sides` | the same name | `tests/walk.rs` |
| `TapeBootTest.programs_in_directory_order` | `test_t64_programs_in_directory_order` | `tests/walk.rs` |
| `TapeBootTest.a_picture_before_the_game_is_stopped` | the same name | `tests/walk.rs` |
| `TapeBootTest.a_game_further_on_is_loaded_by_name` | the same name | `tests/walk.rs` |
| `TapeBootTest.left_alone` | `test_t64_left_alone` | `tests/walk.rs` |
| `ControlTest.names` | `names` | `retro/controls.rs` |
| `ControlTest.the_mouse` | `names` | `retro/controls.rs` |
| `ControlTest.a_disk_swap` | `names`, `scripts` | `retro/controls.rs`, `run.rs` |
| `ControlTest.a_swap_holds_the_disk_out_then_puts_it_in` | the same name | `retro/core.rs` |
| `ControlTest.the_mouse_moves_only_while_held` | the same name | `retro/core.rs` |
| `ControlTest.a_script_plugs_in_a_joystick` | `scripts` | `run.rs` |
| `ControlTest.a_script_takes_keys_and_pad_2` | `scripts` | `run.rs` |
| `WalkAgainTest.a_stuck_disk_is_walked_again_on_a_true_drive` | the same name | `tests/walk.rs` |
| `WalkAgainTest.a_tie_keeps_the_first_and_its_frames` | the same name | `tests/walk.rs` |
| `WalkAgainTest.not_for_a_cartridge_or_a_walk_that_got_going` | the same name | `tests/walk.rs` |
| `JoystickTest.the_words` | the same name | `tests/walk.rs` |
| `JoystickTest.a_game_that_never_ran_is_walked_again` | the same name | `tests/walk.rs` |
| `JoystickTest.not_for_another_system_or_another_stop` | the same name | `tests/walk.rs` |
| `JoystickTest.the_walk_tries_the_stick_first` | the same name | `tests/walk.rs` |
| `WalkCommandTest.no_walk_for_a_system_without_moves` | the same name | `tests/walk.rs` |
| `WalkCommandTest.a_walks_script_only_pins_options` | the same name | `tests/walk.rs` |

## `tests/test_zx.py`

| Python | Rust | In |
|---|---|---|
| `TapeTest.tap_blocks` | the same name | `tests/zx.rs` |
| `TapeTest.tzx_steps_over_other_blocks` | the same name | `tests/zx.rs` |
| `TapeTest.loading_screens` | the same name | `tests/zx.rs` |
| `TapeTest.a_screen_in_colour_with_nothing_drawn_is_a_picture` | the same name | `tests/zx.rs` |
| `TapeTest.colour` | the same name | `tests/zx.rs` |
| `WatchTest.two_frames_running_and_the_state_before` | the same name | `tests/zx.rs` |
| `WatchTest.one_frame_with_the_state_before_it` | the same name | `tests/zx.rs` |
| `WatchTest.another_screen_or_a_late_one_is_not_it` | the same name | `tests/zx.rs` |
| `WatchTest.flashing_cells_are_left_out` | the same name | `tests/zx.rs` |
| `WatchTest.any_border` | the same name | `tests/zx.rs` |
| `WatchTest.colours_must_map_one_to_one` | the same name | `tests/zx.rs` |
| `RomTextTest.cells_in_the_font` | the same name | `tests/zx.rs` |
| `RomTextTest.basics_own_screen` | the same name | `tests/zx.rs` |
| `RomTextTest.the_fingerprints` | the same name | `tests/zx.rs` |
| `FontTextTest.a_page_of_words_in_its_own_font` | the same name | `tests/zx.rs` |
| `FontTextTest.tiles_and_pills_arent` | the same name | `tests/zx.rs` |
| `SnapshotTest.szx_to_z80` | the same name | `tests/zx.rs` |
| `KeyboardTest.keys_and_ports` | the same name | `retro/core.rs` |
| `KeyboardTest.a_restore_lets_go_first` | the same name | `retro/core.rs` |
| `KeyboardTest.the_spectrum_shifts` | the same name | `tests/zx.rs` |
| `ChangedWordsTest.a_choice_toggled_in_the_games_own_font` | the same name | `tests/zx.rs` |
| `ChangedWordsTest.a_sprite_moving_on_a_screen_without_words` | the same name | `tests/zx.rs` |
| `ChangedWordsTest.a_character_of_the_roms_font` | the same name | `tests/zx.rs` |
| `ZXSystemTest.files` | the same name | `tests/zx.rs` |
| `ZXSystemTest.a_scan_keeps_each_machine_to_its_own_tapes` | the same name | `tests/zx.rs` |
| `ZXSystemTest.a_script_may_press_keys` | the same name | `tests/zx.rs` |
| `ZXSystemTest.the_recipe_says_how_the_pad_was_wired` | the same name | `tests/zx.rs` |
| `ZXSystemTest.inner` | the same name | `tests/zx.rs` |
| `DrawingPokeTest.a_menu_drawing_itself_doesnt_answer` | the same name | `tests/zx.rs` |
| `DrawingPokeTest.play_still_answers` | the same name | `tests/zx.rs` |
| `LongerPokeTest.a_game_that_reads_its_keys_now_and_then` | the same name | `tests/zx.rs` |
| `NumberKeyPokeTest.a_scripts_own_number_key_isnt_held_with_the_pokes` | the same name | `tests/zx.rs` |
| `NumberKeyPokeTest.play_on_sinclair_keys_answers` | the same name | `tests/zx.rs` |
| `NumberKeyPokeTest.a_menus_number_choices_dont` | the same name | `tests/zx.rs` |
| `NumberKeyPokeTest.the_pairs` | the same name | `tests/zx.rs` |
| `SpectrumWalkTest.waits_while_the_tape_loads` | the same name | `tests/zx.rs` |
| `SpectrumWalkTest.a_press_took_by_what_shows` | the same name | `tests/zx.rs` |
| `SpectrumWalkTest.a_menu_cycling_its_colours_takes_no_press` | the same name | `tests/zx.rs` |
| `SpectrumWalkTest.the_moves_are_keys_and_fire` | the same name | `tests/zx.rs` |
