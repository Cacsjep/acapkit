//! The C functions of libdevice-data-hub-client-c.so.0, every one of the four headers
//! (datahub/common.h, client.h, writer.h, subscriber.h) of ACAP Native SDK 12.11.0.

use acapkit_dl::library;
use std::ffi::{c_char, c_void};

pub type Ptr = *mut c_void;
pub type Str = *const c_char;
/// `DHError**`
pub type Err = *mut Ptr;

pub type OnConnection = unsafe extern "C" fn(u32, Ptr);
pub type OnTopic = unsafe extern "C" fn(Str, u32, Ptr);
pub type OnInstance = unsafe extern "C" fn(Ptr, u32, Ptr);
pub type OnData = unsafe extern "C" fn(Ptr, Ptr);
pub type OnMatch = unsafe extern "C" fn(u64, u32, Ptr);

library! {
    Lib {
        // common.h: errors
        fn dh_error_get_message(Ptr) -> Str;
        fn dh_error_get_code(Ptr) -> u32;
        fn dh_error_code_to_string(u32) -> Str;
        fn dh_error_to_string(Ptr) -> Str;
        fn dh_error_destroy(Ptr);
        // common.h: timestamps
        fn dh_timestamp_create() -> Ptr;
        fn dh_timestamp_set_with_sec(Ptr, i64);
        fn dh_timestamp_set_with_ms(Ptr, i64);
        fn dh_timestamp_set_current(Ptr);
        fn dh_timestamp_get_as_sec(Ptr) -> i64;
        fn dh_timestamp_get_as_ms(Ptr) -> i64;
        fn dh_timestamp_destroy(Ptr);
        // common.h: topics, data, samples
        fn dh_topic_get_name(Ptr) -> Str;
        fn dh_topic_get_json_definition(Ptr, Err) -> Str;
        fn dh_topic_destroy(Ptr);
        fn dh_topic_data_create() -> Ptr;
        fn dh_topic_data_destroy(Ptr);
        fn dh_topic_data_set_json_data(Ptr, Str, Err) -> bool;
        fn dh_topic_data_get_json_data(Ptr) -> Str;
        fn dh_topic_sample_get_topic_name(Ptr) -> Str;
        fn dh_topic_sample_get_sample_id(Ptr) -> u64;
        fn dh_topic_sample_is_historical(Ptr) -> bool;
        fn dh_topic_sample_get_timestamp(Ptr) -> Ptr;
        fn dh_topic_sample_get_data(Ptr) -> Ptr;
        // common.h: instance keys and instances
        fn dh_instance_keys_create() -> Ptr;
        fn dh_instance_keys_destroy(Ptr);
        fn dh_instance_keys_add_string(Ptr, Str, Str, Err) -> bool;
        fn dh_instance_keys_add_integer(Ptr, Str, i64, Err) -> bool;
        fn dh_instance_keys_has_key(Ptr, Str) -> bool;
        fn dh_instance_keys_get_string(Ptr, Str, *mut Str, Err) -> bool;
        fn dh_instance_keys_get_integer(Ptr, Str, *mut i64, Err) -> bool;
        fn dh_instance_keys_remove(Ptr, Str, Err) -> bool;
        fn dh_topic_instance_get_topic_name(Ptr) -> Str;
        fn dh_topic_instance_get_keys(Ptr) -> Ptr;
        fn dh_topic_instance_get_info(Ptr) -> Str;
        fn dh_topic_instance_destroy(Ptr);
        // common.h: lists
        fn dh_topic_list_get_count(Ptr) -> u32;
        fn dh_topic_list_get_name(Ptr, u32) -> Str;
        fn dh_topic_list_destroy(Ptr);
        fn dh_topic_instance_list_get_count(Ptr) -> u32;
        fn dh_topic_instance_list_get(Ptr, u32) -> Ptr;
        fn dh_topic_instance_list_destroy(Ptr);
        // client.h
        fn dh_client_create(Str, Err) -> Ptr;
        fn dh_client_get_name(Ptr) -> Str;
        fn dh_client_set_connection_update_callback(Ptr, OnConnection, Ptr, Err) -> bool;
        fn dh_client_connect(Ptr, Err) -> bool;
        fn dh_client_disconnect(Ptr, Err) -> bool;
        fn dh_client_destroy(Ptr);
        fn dh_client_get_connection_state(Ptr) -> u32;
        fn dh_client_create_topic_from_file(Ptr, Str, Err) -> Ptr;
        fn dh_client_create_topic(Ptr, Str, Err) -> Ptr;
        fn dh_client_delete_topic(Ptr, Str, Err) -> bool;
        fn dh_client_get_topic_list(Ptr, Err) -> Ptr;
        fn dh_client_get_topic(Ptr, Str, Err) -> Ptr;
        fn dh_client_get_topic_instances(Ptr, Str, Err) -> Ptr;
        fn dh_client_create_writer(Ptr, Str, Str, Err) -> Ptr;
        fn dh_client_create_subscriber(Ptr, Str, Err) -> Ptr;
        fn dh_client_set_logging(Ptr, u32, u32, Err) -> bool;
        // writer.h
        fn dh_writer_destroy(Ptr);
        fn dh_writer_set_consumer_match_update_callback(Ptr, OnMatch, Ptr);
        fn dh_writer_get_name(Ptr) -> Str;
        fn dh_writer_get_topic_name(Ptr) -> Str;
        fn dh_writer_write_data(Ptr, Ptr, Ptr, Ptr, Err) -> bool;
        fn dh_writer_create_instance(Ptr, Ptr, Str, bool, Err) -> bool;
        fn dh_writer_delete_instance(Ptr, Ptr, Err) -> bool;
        fn dh_writer_delete_all_instances(Ptr, Err) -> bool;
        fn dh_writer_register_production(Ptr, Ptr, *mut u64, Err) -> bool;
        fn dh_writer_unregister_production(Ptr, u64, Err) -> bool;
        fn dh_writer_get_consumer_match_status(Ptr, u64, *mut u32, Err) -> bool;
        // subscriber.h
        fn dh_filter_create() -> Ptr;
        fn dh_filter_destroy(Ptr);
        fn dh_filter_add_topic_name(Ptr, Str, Err) -> bool;
        fn dh_filter_add_instance(Ptr, Ptr, Err) -> bool;
        fn dh_filter_add_data_expression(Ptr, Str, Err) -> bool;
        fn dh_subscribe_options_create() -> Ptr;
        fn dh_subscribe_options_destroy(Ptr);
        fn dh_subscribe_options_add_filter(Ptr, Ptr, Err) -> bool;
        fn dh_subscribe_options_set_enable_topic_updates(Ptr, bool);
        fn dh_subscribe_options_set_enable_instance_updates(Ptr, bool);
        fn dh_subscribe_options_set_enable_data_updates(Ptr, bool);
        fn dh_subscribe_options_set_start_from(Ptr, u32);
        fn dh_subscriber_destroy(Ptr);
        fn dh_subscriber_get_name(Ptr) -> Str;
        fn dh_subscriber_set_topic_update_callback(Ptr, OnTopic, Ptr, Err) -> bool;
        fn dh_subscriber_set_instance_update_callback(Ptr, OnInstance, Ptr, Err) -> bool;
        fn dh_subscriber_set_data_callback(Ptr, OnData, Ptr, Err) -> bool;
        fn dh_subscriber_subscribe(Ptr, Ptr, Err) -> bool;
        fn dh_subscriber_unsubscribe(Ptr, Err) -> bool;
    }
}

/// The file name on the device.
pub const FILE: &str = "libdevice-data-hub-client-c.so.0";
