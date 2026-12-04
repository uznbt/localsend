// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'quickshare.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$RsQuickShareEvent {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareEvent);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'RsQuickShareEvent()';
}


}

/// @nodoc
class $RsQuickShareEventCopyWith<$Res>  {
$RsQuickShareEventCopyWith(RsQuickShareEvent _, $Res Function(RsQuickShareEvent) __);
}


/// Adds pattern-matching-related methods to [RsQuickShareEvent].
extension RsQuickShareEventPatterns on RsQuickShareEvent {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( RsQuickShareEvent_Device value)?  device,TResult Function( RsQuickShareEvent_DeviceLost value)?  deviceLost,TResult Function( RsQuickShareEvent_Introduction value)?  introduction,TResult Function( RsQuickShareEvent_Progress value)?  progress,TResult Function( RsQuickShareEvent_FileReceived value)?  fileReceived,TResult Function( RsQuickShareEvent_Completed value)?  completed,TResult Function( RsQuickShareEvent_Failed value)?  failed,TResult Function( RsQuickShareEvent_DiscoveryFailed value)?  discoveryFailed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case RsQuickShareEvent_Device() when device != null:
return device(_that);case RsQuickShareEvent_DeviceLost() when deviceLost != null:
return deviceLost(_that);case RsQuickShareEvent_Introduction() when introduction != null:
return introduction(_that);case RsQuickShareEvent_Progress() when progress != null:
return progress(_that);case RsQuickShareEvent_FileReceived() when fileReceived != null:
return fileReceived(_that);case RsQuickShareEvent_Completed() when completed != null:
return completed(_that);case RsQuickShareEvent_Failed() when failed != null:
return failed(_that);case RsQuickShareEvent_DiscoveryFailed() when discoveryFailed != null:
return discoveryFailed(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( RsQuickShareEvent_Device value)  device,required TResult Function( RsQuickShareEvent_DeviceLost value)  deviceLost,required TResult Function( RsQuickShareEvent_Introduction value)  introduction,required TResult Function( RsQuickShareEvent_Progress value)  progress,required TResult Function( RsQuickShareEvent_FileReceived value)  fileReceived,required TResult Function( RsQuickShareEvent_Completed value)  completed,required TResult Function( RsQuickShareEvent_Failed value)  failed,required TResult Function( RsQuickShareEvent_DiscoveryFailed value)  discoveryFailed,}){
final _that = this;
switch (_that) {
case RsQuickShareEvent_Device():
return device(_that);case RsQuickShareEvent_DeviceLost():
return deviceLost(_that);case RsQuickShareEvent_Introduction():
return introduction(_that);case RsQuickShareEvent_Progress():
return progress(_that);case RsQuickShareEvent_FileReceived():
return fileReceived(_that);case RsQuickShareEvent_Completed():
return completed(_that);case RsQuickShareEvent_Failed():
return failed(_that);case RsQuickShareEvent_DiscoveryFailed():
return discoveryFailed(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( RsQuickShareEvent_Device value)?  device,TResult? Function( RsQuickShareEvent_DeviceLost value)?  deviceLost,TResult? Function( RsQuickShareEvent_Introduction value)?  introduction,TResult? Function( RsQuickShareEvent_Progress value)?  progress,TResult? Function( RsQuickShareEvent_FileReceived value)?  fileReceived,TResult? Function( RsQuickShareEvent_Completed value)?  completed,TResult? Function( RsQuickShareEvent_Failed value)?  failed,TResult? Function( RsQuickShareEvent_DiscoveryFailed value)?  discoveryFailed,}){
final _that = this;
switch (_that) {
case RsQuickShareEvent_Device() when device != null:
return device(_that);case RsQuickShareEvent_DeviceLost() when deviceLost != null:
return deviceLost(_that);case RsQuickShareEvent_Introduction() when introduction != null:
return introduction(_that);case RsQuickShareEvent_Progress() when progress != null:
return progress(_that);case RsQuickShareEvent_FileReceived() when fileReceived != null:
return fileReceived(_that);case RsQuickShareEvent_Completed() when completed != null:
return completed(_that);case RsQuickShareEvent_Failed() when failed != null:
return failed(_that);case RsQuickShareEvent_DiscoveryFailed() when discoveryFailed != null:
return discoveryFailed(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( RsQuickShareDevice field0)?  device,TResult Function( String endpointId)?  deviceLost,TResult Function( BigInt connectionId,  String peerAlias,  int peerDeviceType,  String pin,  List<RsQuickShareIncomingFile> files)?  introduction,TResult Function( BigInt connectionId,  PlatformInt64 payloadId,  BigInt transferred,  BigInt total)?  progress,TResult Function( BigInt connectionId,  RsQuickShareReceivedFile file)?  fileReceived,TResult Function( BigInt connectionId)?  completed,TResult Function( BigInt connectionId,  String error)?  failed,TResult Function( String field0)?  discoveryFailed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case RsQuickShareEvent_Device() when device != null:
return device(_that.field0);case RsQuickShareEvent_DeviceLost() when deviceLost != null:
return deviceLost(_that.endpointId);case RsQuickShareEvent_Introduction() when introduction != null:
return introduction(_that.connectionId,_that.peerAlias,_that.peerDeviceType,_that.pin,_that.files);case RsQuickShareEvent_Progress() when progress != null:
return progress(_that.connectionId,_that.payloadId,_that.transferred,_that.total);case RsQuickShareEvent_FileReceived() when fileReceived != null:
return fileReceived(_that.connectionId,_that.file);case RsQuickShareEvent_Completed() when completed != null:
return completed(_that.connectionId);case RsQuickShareEvent_Failed() when failed != null:
return failed(_that.connectionId,_that.error);case RsQuickShareEvent_DiscoveryFailed() when discoveryFailed != null:
return discoveryFailed(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( RsQuickShareDevice field0)  device,required TResult Function( String endpointId)  deviceLost,required TResult Function( BigInt connectionId,  String peerAlias,  int peerDeviceType,  String pin,  List<RsQuickShareIncomingFile> files)  introduction,required TResult Function( BigInt connectionId,  PlatformInt64 payloadId,  BigInt transferred,  BigInt total)  progress,required TResult Function( BigInt connectionId,  RsQuickShareReceivedFile file)  fileReceived,required TResult Function( BigInt connectionId)  completed,required TResult Function( BigInt connectionId,  String error)  failed,required TResult Function( String field0)  discoveryFailed,}) {final _that = this;
switch (_that) {
case RsQuickShareEvent_Device():
return device(_that.field0);case RsQuickShareEvent_DeviceLost():
return deviceLost(_that.endpointId);case RsQuickShareEvent_Introduction():
return introduction(_that.connectionId,_that.peerAlias,_that.peerDeviceType,_that.pin,_that.files);case RsQuickShareEvent_Progress():
return progress(_that.connectionId,_that.payloadId,_that.transferred,_that.total);case RsQuickShareEvent_FileReceived():
return fileReceived(_that.connectionId,_that.file);case RsQuickShareEvent_Completed():
return completed(_that.connectionId);case RsQuickShareEvent_Failed():
return failed(_that.connectionId,_that.error);case RsQuickShareEvent_DiscoveryFailed():
return discoveryFailed(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( RsQuickShareDevice field0)?  device,TResult? Function( String endpointId)?  deviceLost,TResult? Function( BigInt connectionId,  String peerAlias,  int peerDeviceType,  String pin,  List<RsQuickShareIncomingFile> files)?  introduction,TResult? Function( BigInt connectionId,  PlatformInt64 payloadId,  BigInt transferred,  BigInt total)?  progress,TResult? Function( BigInt connectionId,  RsQuickShareReceivedFile file)?  fileReceived,TResult? Function( BigInt connectionId)?  completed,TResult? Function( BigInt connectionId,  String error)?  failed,TResult? Function( String field0)?  discoveryFailed,}) {final _that = this;
switch (_that) {
case RsQuickShareEvent_Device() when device != null:
return device(_that.field0);case RsQuickShareEvent_DeviceLost() when deviceLost != null:
return deviceLost(_that.endpointId);case RsQuickShareEvent_Introduction() when introduction != null:
return introduction(_that.connectionId,_that.peerAlias,_that.peerDeviceType,_that.pin,_that.files);case RsQuickShareEvent_Progress() when progress != null:
return progress(_that.connectionId,_that.payloadId,_that.transferred,_that.total);case RsQuickShareEvent_FileReceived() when fileReceived != null:
return fileReceived(_that.connectionId,_that.file);case RsQuickShareEvent_Completed() when completed != null:
return completed(_that.connectionId);case RsQuickShareEvent_Failed() when failed != null:
return failed(_that.connectionId,_that.error);case RsQuickShareEvent_DiscoveryFailed() when discoveryFailed != null:
return discoveryFailed(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class RsQuickShareEvent_Device extends RsQuickShareEvent {
  const RsQuickShareEvent_Device(this.field0): super._();
  

 final  RsQuickShareDevice field0;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareEvent_DeviceCopyWith<RsQuickShareEvent_Device> get copyWith => _$RsQuickShareEvent_DeviceCopyWithImpl<RsQuickShareEvent_Device>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareEvent_Device&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'RsQuickShareEvent.device(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareEvent_DeviceCopyWith<$Res> implements $RsQuickShareEventCopyWith<$Res> {
  factory $RsQuickShareEvent_DeviceCopyWith(RsQuickShareEvent_Device value, $Res Function(RsQuickShareEvent_Device) _then) = _$RsQuickShareEvent_DeviceCopyWithImpl;
@useResult
$Res call({
 RsQuickShareDevice field0
});




}
/// @nodoc
class _$RsQuickShareEvent_DeviceCopyWithImpl<$Res>
    implements $RsQuickShareEvent_DeviceCopyWith<$Res> {
  _$RsQuickShareEvent_DeviceCopyWithImpl(this._self, this._then);

  final RsQuickShareEvent_Device _self;
  final $Res Function(RsQuickShareEvent_Device) _then;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(RsQuickShareEvent_Device(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as RsQuickShareDevice,
  ));
}


}

/// @nodoc


class RsQuickShareEvent_DeviceLost extends RsQuickShareEvent {
  const RsQuickShareEvent_DeviceLost({required this.endpointId}): super._();
  

 final  String endpointId;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareEvent_DeviceLostCopyWith<RsQuickShareEvent_DeviceLost> get copyWith => _$RsQuickShareEvent_DeviceLostCopyWithImpl<RsQuickShareEvent_DeviceLost>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareEvent_DeviceLost&&(identical(other.endpointId, endpointId) || other.endpointId == endpointId));
}


@override
int get hashCode => Object.hash(runtimeType,endpointId);

@override
String toString() {
  return 'RsQuickShareEvent.deviceLost(endpointId: $endpointId)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareEvent_DeviceLostCopyWith<$Res> implements $RsQuickShareEventCopyWith<$Res> {
  factory $RsQuickShareEvent_DeviceLostCopyWith(RsQuickShareEvent_DeviceLost value, $Res Function(RsQuickShareEvent_DeviceLost) _then) = _$RsQuickShareEvent_DeviceLostCopyWithImpl;
@useResult
$Res call({
 String endpointId
});




}
/// @nodoc
class _$RsQuickShareEvent_DeviceLostCopyWithImpl<$Res>
    implements $RsQuickShareEvent_DeviceLostCopyWith<$Res> {
  _$RsQuickShareEvent_DeviceLostCopyWithImpl(this._self, this._then);

  final RsQuickShareEvent_DeviceLost _self;
  final $Res Function(RsQuickShareEvent_DeviceLost) _then;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? endpointId = null,}) {
  return _then(RsQuickShareEvent_DeviceLost(
endpointId: null == endpointId ? _self.endpointId : endpointId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class RsQuickShareEvent_Introduction extends RsQuickShareEvent {
  const RsQuickShareEvent_Introduction({required this.connectionId, required this.peerAlias, required this.peerDeviceType, required this.pin, required final  List<RsQuickShareIncomingFile> files}): _files = files,super._();
  

 final  BigInt connectionId;
 final  String peerAlias;
 final  int peerDeviceType;
 final  String pin;
 final  List<RsQuickShareIncomingFile> _files;
 List<RsQuickShareIncomingFile> get files {
  if (_files is EqualUnmodifiableListView) return _files;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_files);
}


/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareEvent_IntroductionCopyWith<RsQuickShareEvent_Introduction> get copyWith => _$RsQuickShareEvent_IntroductionCopyWithImpl<RsQuickShareEvent_Introduction>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareEvent_Introduction&&(identical(other.connectionId, connectionId) || other.connectionId == connectionId)&&(identical(other.peerAlias, peerAlias) || other.peerAlias == peerAlias)&&(identical(other.peerDeviceType, peerDeviceType) || other.peerDeviceType == peerDeviceType)&&(identical(other.pin, pin) || other.pin == pin)&&const DeepCollectionEquality().equals(other._files, _files));
}


@override
int get hashCode => Object.hash(runtimeType,connectionId,peerAlias,peerDeviceType,pin,const DeepCollectionEquality().hash(_files));

@override
String toString() {
  return 'RsQuickShareEvent.introduction(connectionId: $connectionId, peerAlias: $peerAlias, peerDeviceType: $peerDeviceType, pin: $pin, files: $files)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareEvent_IntroductionCopyWith<$Res> implements $RsQuickShareEventCopyWith<$Res> {
  factory $RsQuickShareEvent_IntroductionCopyWith(RsQuickShareEvent_Introduction value, $Res Function(RsQuickShareEvent_Introduction) _then) = _$RsQuickShareEvent_IntroductionCopyWithImpl;
@useResult
$Res call({
 BigInt connectionId, String peerAlias, int peerDeviceType, String pin, List<RsQuickShareIncomingFile> files
});




}
/// @nodoc
class _$RsQuickShareEvent_IntroductionCopyWithImpl<$Res>
    implements $RsQuickShareEvent_IntroductionCopyWith<$Res> {
  _$RsQuickShareEvent_IntroductionCopyWithImpl(this._self, this._then);

  final RsQuickShareEvent_Introduction _self;
  final $Res Function(RsQuickShareEvent_Introduction) _then;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? connectionId = null,Object? peerAlias = null,Object? peerDeviceType = null,Object? pin = null,Object? files = null,}) {
  return _then(RsQuickShareEvent_Introduction(
connectionId: null == connectionId ? _self.connectionId : connectionId // ignore: cast_nullable_to_non_nullable
as BigInt,peerAlias: null == peerAlias ? _self.peerAlias : peerAlias // ignore: cast_nullable_to_non_nullable
as String,peerDeviceType: null == peerDeviceType ? _self.peerDeviceType : peerDeviceType // ignore: cast_nullable_to_non_nullable
as int,pin: null == pin ? _self.pin : pin // ignore: cast_nullable_to_non_nullable
as String,files: null == files ? _self._files : files // ignore: cast_nullable_to_non_nullable
as List<RsQuickShareIncomingFile>,
  ));
}


}

/// @nodoc


class RsQuickShareEvent_Progress extends RsQuickShareEvent {
  const RsQuickShareEvent_Progress({required this.connectionId, required this.payloadId, required this.transferred, required this.total}): super._();
  

 final  BigInt connectionId;
 final  PlatformInt64 payloadId;
 final  BigInt transferred;
 final  BigInt total;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareEvent_ProgressCopyWith<RsQuickShareEvent_Progress> get copyWith => _$RsQuickShareEvent_ProgressCopyWithImpl<RsQuickShareEvent_Progress>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareEvent_Progress&&(identical(other.connectionId, connectionId) || other.connectionId == connectionId)&&(identical(other.payloadId, payloadId) || other.payloadId == payloadId)&&(identical(other.transferred, transferred) || other.transferred == transferred)&&(identical(other.total, total) || other.total == total));
}


@override
int get hashCode => Object.hash(runtimeType,connectionId,payloadId,transferred,total);

@override
String toString() {
  return 'RsQuickShareEvent.progress(connectionId: $connectionId, payloadId: $payloadId, transferred: $transferred, total: $total)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareEvent_ProgressCopyWith<$Res> implements $RsQuickShareEventCopyWith<$Res> {
  factory $RsQuickShareEvent_ProgressCopyWith(RsQuickShareEvent_Progress value, $Res Function(RsQuickShareEvent_Progress) _then) = _$RsQuickShareEvent_ProgressCopyWithImpl;
@useResult
$Res call({
 BigInt connectionId, PlatformInt64 payloadId, BigInt transferred, BigInt total
});




}
/// @nodoc
class _$RsQuickShareEvent_ProgressCopyWithImpl<$Res>
    implements $RsQuickShareEvent_ProgressCopyWith<$Res> {
  _$RsQuickShareEvent_ProgressCopyWithImpl(this._self, this._then);

  final RsQuickShareEvent_Progress _self;
  final $Res Function(RsQuickShareEvent_Progress) _then;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? connectionId = null,Object? payloadId = null,Object? transferred = null,Object? total = null,}) {
  return _then(RsQuickShareEvent_Progress(
connectionId: null == connectionId ? _self.connectionId : connectionId // ignore: cast_nullable_to_non_nullable
as BigInt,payloadId: null == payloadId ? _self.payloadId : payloadId // ignore: cast_nullable_to_non_nullable
as PlatformInt64,transferred: null == transferred ? _self.transferred : transferred // ignore: cast_nullable_to_non_nullable
as BigInt,total: null == total ? _self.total : total // ignore: cast_nullable_to_non_nullable
as BigInt,
  ));
}


}

/// @nodoc


class RsQuickShareEvent_FileReceived extends RsQuickShareEvent {
  const RsQuickShareEvent_FileReceived({required this.connectionId, required this.file}): super._();
  

 final  BigInt connectionId;
 final  RsQuickShareReceivedFile file;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareEvent_FileReceivedCopyWith<RsQuickShareEvent_FileReceived> get copyWith => _$RsQuickShareEvent_FileReceivedCopyWithImpl<RsQuickShareEvent_FileReceived>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareEvent_FileReceived&&(identical(other.connectionId, connectionId) || other.connectionId == connectionId)&&(identical(other.file, file) || other.file == file));
}


@override
int get hashCode => Object.hash(runtimeType,connectionId,file);

@override
String toString() {
  return 'RsQuickShareEvent.fileReceived(connectionId: $connectionId, file: $file)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareEvent_FileReceivedCopyWith<$Res> implements $RsQuickShareEventCopyWith<$Res> {
  factory $RsQuickShareEvent_FileReceivedCopyWith(RsQuickShareEvent_FileReceived value, $Res Function(RsQuickShareEvent_FileReceived) _then) = _$RsQuickShareEvent_FileReceivedCopyWithImpl;
@useResult
$Res call({
 BigInt connectionId, RsQuickShareReceivedFile file
});




}
/// @nodoc
class _$RsQuickShareEvent_FileReceivedCopyWithImpl<$Res>
    implements $RsQuickShareEvent_FileReceivedCopyWith<$Res> {
  _$RsQuickShareEvent_FileReceivedCopyWithImpl(this._self, this._then);

  final RsQuickShareEvent_FileReceived _self;
  final $Res Function(RsQuickShareEvent_FileReceived) _then;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? connectionId = null,Object? file = null,}) {
  return _then(RsQuickShareEvent_FileReceived(
connectionId: null == connectionId ? _self.connectionId : connectionId // ignore: cast_nullable_to_non_nullable
as BigInt,file: null == file ? _self.file : file // ignore: cast_nullable_to_non_nullable
as RsQuickShareReceivedFile,
  ));
}


}

/// @nodoc


class RsQuickShareEvent_Completed extends RsQuickShareEvent {
  const RsQuickShareEvent_Completed({required this.connectionId}): super._();
  

 final  BigInt connectionId;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareEvent_CompletedCopyWith<RsQuickShareEvent_Completed> get copyWith => _$RsQuickShareEvent_CompletedCopyWithImpl<RsQuickShareEvent_Completed>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareEvent_Completed&&(identical(other.connectionId, connectionId) || other.connectionId == connectionId));
}


@override
int get hashCode => Object.hash(runtimeType,connectionId);

@override
String toString() {
  return 'RsQuickShareEvent.completed(connectionId: $connectionId)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareEvent_CompletedCopyWith<$Res> implements $RsQuickShareEventCopyWith<$Res> {
  factory $RsQuickShareEvent_CompletedCopyWith(RsQuickShareEvent_Completed value, $Res Function(RsQuickShareEvent_Completed) _then) = _$RsQuickShareEvent_CompletedCopyWithImpl;
@useResult
$Res call({
 BigInt connectionId
});




}
/// @nodoc
class _$RsQuickShareEvent_CompletedCopyWithImpl<$Res>
    implements $RsQuickShareEvent_CompletedCopyWith<$Res> {
  _$RsQuickShareEvent_CompletedCopyWithImpl(this._self, this._then);

  final RsQuickShareEvent_Completed _self;
  final $Res Function(RsQuickShareEvent_Completed) _then;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? connectionId = null,}) {
  return _then(RsQuickShareEvent_Completed(
connectionId: null == connectionId ? _self.connectionId : connectionId // ignore: cast_nullable_to_non_nullable
as BigInt,
  ));
}


}

/// @nodoc


class RsQuickShareEvent_Failed extends RsQuickShareEvent {
  const RsQuickShareEvent_Failed({required this.connectionId, required this.error}): super._();
  

 final  BigInt connectionId;
 final  String error;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareEvent_FailedCopyWith<RsQuickShareEvent_Failed> get copyWith => _$RsQuickShareEvent_FailedCopyWithImpl<RsQuickShareEvent_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareEvent_Failed&&(identical(other.connectionId, connectionId) || other.connectionId == connectionId)&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode => Object.hash(runtimeType,connectionId,error);

@override
String toString() {
  return 'RsQuickShareEvent.failed(connectionId: $connectionId, error: $error)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareEvent_FailedCopyWith<$Res> implements $RsQuickShareEventCopyWith<$Res> {
  factory $RsQuickShareEvent_FailedCopyWith(RsQuickShareEvent_Failed value, $Res Function(RsQuickShareEvent_Failed) _then) = _$RsQuickShareEvent_FailedCopyWithImpl;
@useResult
$Res call({
 BigInt connectionId, String error
});




}
/// @nodoc
class _$RsQuickShareEvent_FailedCopyWithImpl<$Res>
    implements $RsQuickShareEvent_FailedCopyWith<$Res> {
  _$RsQuickShareEvent_FailedCopyWithImpl(this._self, this._then);

  final RsQuickShareEvent_Failed _self;
  final $Res Function(RsQuickShareEvent_Failed) _then;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? connectionId = null,Object? error = null,}) {
  return _then(RsQuickShareEvent_Failed(
connectionId: null == connectionId ? _self.connectionId : connectionId // ignore: cast_nullable_to_non_nullable
as BigInt,error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class RsQuickShareEvent_DiscoveryFailed extends RsQuickShareEvent {
  const RsQuickShareEvent_DiscoveryFailed(this.field0): super._();
  

 final  String field0;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareEvent_DiscoveryFailedCopyWith<RsQuickShareEvent_DiscoveryFailed> get copyWith => _$RsQuickShareEvent_DiscoveryFailedCopyWithImpl<RsQuickShareEvent_DiscoveryFailed>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareEvent_DiscoveryFailed&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'RsQuickShareEvent.discoveryFailed(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareEvent_DiscoveryFailedCopyWith<$Res> implements $RsQuickShareEventCopyWith<$Res> {
  factory $RsQuickShareEvent_DiscoveryFailedCopyWith(RsQuickShareEvent_DiscoveryFailed value, $Res Function(RsQuickShareEvent_DiscoveryFailed) _then) = _$RsQuickShareEvent_DiscoveryFailedCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$RsQuickShareEvent_DiscoveryFailedCopyWithImpl<$Res>
    implements $RsQuickShareEvent_DiscoveryFailedCopyWith<$Res> {
  _$RsQuickShareEvent_DiscoveryFailedCopyWithImpl(this._self, this._then);

  final RsQuickShareEvent_DiscoveryFailed _self;
  final $Res Function(RsQuickShareEvent_DiscoveryFailed) _then;

/// Create a copy of RsQuickShareEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(RsQuickShareEvent_DiscoveryFailed(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$RsQuickShareSendEvent {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareSendEvent);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'RsQuickShareSendEvent()';
}


}

/// @nodoc
class $RsQuickShareSendEventCopyWith<$Res>  {
$RsQuickShareSendEventCopyWith(RsQuickShareSendEvent _, $Res Function(RsQuickShareSendEvent) __);
}


/// Adds pattern-matching-related methods to [RsQuickShareSendEvent].
extension RsQuickShareSendEventPatterns on RsQuickShareSendEvent {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( RsQuickShareSendEvent_Connected value)?  connected,TResult Function( RsQuickShareSendEvent_Progress value)?  progress,TResult Function( RsQuickShareSendEvent_Finished value)?  finished,TResult Function( RsQuickShareSendEvent_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case RsQuickShareSendEvent_Connected() when connected != null:
return connected(_that);case RsQuickShareSendEvent_Progress() when progress != null:
return progress(_that);case RsQuickShareSendEvent_Finished() when finished != null:
return finished(_that);case RsQuickShareSendEvent_Failed() when failed != null:
return failed(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( RsQuickShareSendEvent_Connected value)  connected,required TResult Function( RsQuickShareSendEvent_Progress value)  progress,required TResult Function( RsQuickShareSendEvent_Finished value)  finished,required TResult Function( RsQuickShareSendEvent_Failed value)  failed,}){
final _that = this;
switch (_that) {
case RsQuickShareSendEvent_Connected():
return connected(_that);case RsQuickShareSendEvent_Progress():
return progress(_that);case RsQuickShareSendEvent_Finished():
return finished(_that);case RsQuickShareSendEvent_Failed():
return failed(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( RsQuickShareSendEvent_Connected value)?  connected,TResult? Function( RsQuickShareSendEvent_Progress value)?  progress,TResult? Function( RsQuickShareSendEvent_Finished value)?  finished,TResult? Function( RsQuickShareSendEvent_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case RsQuickShareSendEvent_Connected() when connected != null:
return connected(_that);case RsQuickShareSendEvent_Progress() when progress != null:
return progress(_that);case RsQuickShareSendEvent_Finished() when finished != null:
return finished(_that);case RsQuickShareSendEvent_Failed() when failed != null:
return failed(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String peerAlias,  String pin)?  connected,TResult Function( BigInt transferred,  BigInt total)?  progress,TResult Function()?  finished,TResult Function( String field0)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case RsQuickShareSendEvent_Connected() when connected != null:
return connected(_that.peerAlias,_that.pin);case RsQuickShareSendEvent_Progress() when progress != null:
return progress(_that.transferred,_that.total);case RsQuickShareSendEvent_Finished() when finished != null:
return finished();case RsQuickShareSendEvent_Failed() when failed != null:
return failed(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String peerAlias,  String pin)  connected,required TResult Function( BigInt transferred,  BigInt total)  progress,required TResult Function()  finished,required TResult Function( String field0)  failed,}) {final _that = this;
switch (_that) {
case RsQuickShareSendEvent_Connected():
return connected(_that.peerAlias,_that.pin);case RsQuickShareSendEvent_Progress():
return progress(_that.transferred,_that.total);case RsQuickShareSendEvent_Finished():
return finished();case RsQuickShareSendEvent_Failed():
return failed(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String peerAlias,  String pin)?  connected,TResult? Function( BigInt transferred,  BigInt total)?  progress,TResult? Function()?  finished,TResult? Function( String field0)?  failed,}) {final _that = this;
switch (_that) {
case RsQuickShareSendEvent_Connected() when connected != null:
return connected(_that.peerAlias,_that.pin);case RsQuickShareSendEvent_Progress() when progress != null:
return progress(_that.transferred,_that.total);case RsQuickShareSendEvent_Finished() when finished != null:
return finished();case RsQuickShareSendEvent_Failed() when failed != null:
return failed(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class RsQuickShareSendEvent_Connected extends RsQuickShareSendEvent {
  const RsQuickShareSendEvent_Connected({required this.peerAlias, required this.pin}): super._();
  

 final  String peerAlias;
 final  String pin;

/// Create a copy of RsQuickShareSendEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareSendEvent_ConnectedCopyWith<RsQuickShareSendEvent_Connected> get copyWith => _$RsQuickShareSendEvent_ConnectedCopyWithImpl<RsQuickShareSendEvent_Connected>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareSendEvent_Connected&&(identical(other.peerAlias, peerAlias) || other.peerAlias == peerAlias)&&(identical(other.pin, pin) || other.pin == pin));
}


@override
int get hashCode => Object.hash(runtimeType,peerAlias,pin);

@override
String toString() {
  return 'RsQuickShareSendEvent.connected(peerAlias: $peerAlias, pin: $pin)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareSendEvent_ConnectedCopyWith<$Res> implements $RsQuickShareSendEventCopyWith<$Res> {
  factory $RsQuickShareSendEvent_ConnectedCopyWith(RsQuickShareSendEvent_Connected value, $Res Function(RsQuickShareSendEvent_Connected) _then) = _$RsQuickShareSendEvent_ConnectedCopyWithImpl;
@useResult
$Res call({
 String peerAlias, String pin
});




}
/// @nodoc
class _$RsQuickShareSendEvent_ConnectedCopyWithImpl<$Res>
    implements $RsQuickShareSendEvent_ConnectedCopyWith<$Res> {
  _$RsQuickShareSendEvent_ConnectedCopyWithImpl(this._self, this._then);

  final RsQuickShareSendEvent_Connected _self;
  final $Res Function(RsQuickShareSendEvent_Connected) _then;

/// Create a copy of RsQuickShareSendEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? peerAlias = null,Object? pin = null,}) {
  return _then(RsQuickShareSendEvent_Connected(
peerAlias: null == peerAlias ? _self.peerAlias : peerAlias // ignore: cast_nullable_to_non_nullable
as String,pin: null == pin ? _self.pin : pin // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class RsQuickShareSendEvent_Progress extends RsQuickShareSendEvent {
  const RsQuickShareSendEvent_Progress({required this.transferred, required this.total}): super._();
  

 final  BigInt transferred;
 final  BigInt total;

/// Create a copy of RsQuickShareSendEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareSendEvent_ProgressCopyWith<RsQuickShareSendEvent_Progress> get copyWith => _$RsQuickShareSendEvent_ProgressCopyWithImpl<RsQuickShareSendEvent_Progress>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareSendEvent_Progress&&(identical(other.transferred, transferred) || other.transferred == transferred)&&(identical(other.total, total) || other.total == total));
}


@override
int get hashCode => Object.hash(runtimeType,transferred,total);

@override
String toString() {
  return 'RsQuickShareSendEvent.progress(transferred: $transferred, total: $total)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareSendEvent_ProgressCopyWith<$Res> implements $RsQuickShareSendEventCopyWith<$Res> {
  factory $RsQuickShareSendEvent_ProgressCopyWith(RsQuickShareSendEvent_Progress value, $Res Function(RsQuickShareSendEvent_Progress) _then) = _$RsQuickShareSendEvent_ProgressCopyWithImpl;
@useResult
$Res call({
 BigInt transferred, BigInt total
});




}
/// @nodoc
class _$RsQuickShareSendEvent_ProgressCopyWithImpl<$Res>
    implements $RsQuickShareSendEvent_ProgressCopyWith<$Res> {
  _$RsQuickShareSendEvent_ProgressCopyWithImpl(this._self, this._then);

  final RsQuickShareSendEvent_Progress _self;
  final $Res Function(RsQuickShareSendEvent_Progress) _then;

/// Create a copy of RsQuickShareSendEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? transferred = null,Object? total = null,}) {
  return _then(RsQuickShareSendEvent_Progress(
transferred: null == transferred ? _self.transferred : transferred // ignore: cast_nullable_to_non_nullable
as BigInt,total: null == total ? _self.total : total // ignore: cast_nullable_to_non_nullable
as BigInt,
  ));
}


}

/// @nodoc


class RsQuickShareSendEvent_Finished extends RsQuickShareSendEvent {
  const RsQuickShareSendEvent_Finished(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareSendEvent_Finished);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'RsQuickShareSendEvent.finished()';
}


}




/// @nodoc


class RsQuickShareSendEvent_Failed extends RsQuickShareSendEvent {
  const RsQuickShareSendEvent_Failed(this.field0): super._();
  

 final  String field0;

/// Create a copy of RsQuickShareSendEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareSendEvent_FailedCopyWith<RsQuickShareSendEvent_Failed> get copyWith => _$RsQuickShareSendEvent_FailedCopyWithImpl<RsQuickShareSendEvent_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareSendEvent_Failed&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'RsQuickShareSendEvent.failed(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareSendEvent_FailedCopyWith<$Res> implements $RsQuickShareSendEventCopyWith<$Res> {
  factory $RsQuickShareSendEvent_FailedCopyWith(RsQuickShareSendEvent_Failed value, $Res Function(RsQuickShareSendEvent_Failed) _then) = _$RsQuickShareSendEvent_FailedCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$RsQuickShareSendEvent_FailedCopyWithImpl<$Res>
    implements $RsQuickShareSendEvent_FailedCopyWith<$Res> {
  _$RsQuickShareSendEvent_FailedCopyWithImpl(this._self, this._then);

  final RsQuickShareSendEvent_Failed _self;
  final $Res Function(RsQuickShareSendEvent_Failed) _then;

/// Create a copy of RsQuickShareSendEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(RsQuickShareSendEvent_Failed(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$RsQuickShareSendItem {

 String get field0;
/// Create a copy of RsQuickShareSendItem
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareSendItemCopyWith<RsQuickShareSendItem> get copyWith => _$RsQuickShareSendItemCopyWithImpl<RsQuickShareSendItem>(this as RsQuickShareSendItem, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareSendItem&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'RsQuickShareSendItem(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareSendItemCopyWith<$Res>  {
  factory $RsQuickShareSendItemCopyWith(RsQuickShareSendItem value, $Res Function(RsQuickShareSendItem) _then) = _$RsQuickShareSendItemCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$RsQuickShareSendItemCopyWithImpl<$Res>
    implements $RsQuickShareSendItemCopyWith<$Res> {
  _$RsQuickShareSendItemCopyWithImpl(this._self, this._then);

  final RsQuickShareSendItem _self;
  final $Res Function(RsQuickShareSendItem) _then;

/// Create a copy of RsQuickShareSendItem
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') @override $Res call({Object? field0 = null,}) {
  return _then(_self.copyWith(
field0: null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}

}


/// Adds pattern-matching-related methods to [RsQuickShareSendItem].
extension RsQuickShareSendItemPatterns on RsQuickShareSendItem {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( RsQuickShareSendItem_File value)?  file,TResult Function( RsQuickShareSendItem_Text value)?  text,required TResult orElse(),}){
final _that = this;
switch (_that) {
case RsQuickShareSendItem_File() when file != null:
return file(_that);case RsQuickShareSendItem_Text() when text != null:
return text(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( RsQuickShareSendItem_File value)  file,required TResult Function( RsQuickShareSendItem_Text value)  text,}){
final _that = this;
switch (_that) {
case RsQuickShareSendItem_File():
return file(_that);case RsQuickShareSendItem_Text():
return text(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( RsQuickShareSendItem_File value)?  file,TResult? Function( RsQuickShareSendItem_Text value)?  text,}){
final _that = this;
switch (_that) {
case RsQuickShareSendItem_File() when file != null:
return file(_that);case RsQuickShareSendItem_Text() when text != null:
return text(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String field0)?  file,TResult Function( String field0)?  text,required TResult orElse(),}) {final _that = this;
switch (_that) {
case RsQuickShareSendItem_File() when file != null:
return file(_that.field0);case RsQuickShareSendItem_Text() when text != null:
return text(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String field0)  file,required TResult Function( String field0)  text,}) {final _that = this;
switch (_that) {
case RsQuickShareSendItem_File():
return file(_that.field0);case RsQuickShareSendItem_Text():
return text(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String field0)?  file,TResult? Function( String field0)?  text,}) {final _that = this;
switch (_that) {
case RsQuickShareSendItem_File() when file != null:
return file(_that.field0);case RsQuickShareSendItem_Text() when text != null:
return text(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class RsQuickShareSendItem_File extends RsQuickShareSendItem {
  const RsQuickShareSendItem_File(this.field0): super._();
  

@override final  String field0;

/// Create a copy of RsQuickShareSendItem
/// with the given fields replaced by the non-null parameter values.
@override @JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareSendItem_FileCopyWith<RsQuickShareSendItem_File> get copyWith => _$RsQuickShareSendItem_FileCopyWithImpl<RsQuickShareSendItem_File>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareSendItem_File&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'RsQuickShareSendItem.file(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareSendItem_FileCopyWith<$Res> implements $RsQuickShareSendItemCopyWith<$Res> {
  factory $RsQuickShareSendItem_FileCopyWith(RsQuickShareSendItem_File value, $Res Function(RsQuickShareSendItem_File) _then) = _$RsQuickShareSendItem_FileCopyWithImpl;
@override @useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$RsQuickShareSendItem_FileCopyWithImpl<$Res>
    implements $RsQuickShareSendItem_FileCopyWith<$Res> {
  _$RsQuickShareSendItem_FileCopyWithImpl(this._self, this._then);

  final RsQuickShareSendItem_File _self;
  final $Res Function(RsQuickShareSendItem_File) _then;

/// Create a copy of RsQuickShareSendItem
/// with the given fields replaced by the non-null parameter values.
@override @pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(RsQuickShareSendItem_File(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class RsQuickShareSendItem_Text extends RsQuickShareSendItem {
  const RsQuickShareSendItem_Text(this.field0): super._();
  

@override final  String field0;

/// Create a copy of RsQuickShareSendItem
/// with the given fields replaced by the non-null parameter values.
@override @JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RsQuickShareSendItem_TextCopyWith<RsQuickShareSendItem_Text> get copyWith => _$RsQuickShareSendItem_TextCopyWithImpl<RsQuickShareSendItem_Text>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is RsQuickShareSendItem_Text&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'RsQuickShareSendItem.text(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $RsQuickShareSendItem_TextCopyWith<$Res> implements $RsQuickShareSendItemCopyWith<$Res> {
  factory $RsQuickShareSendItem_TextCopyWith(RsQuickShareSendItem_Text value, $Res Function(RsQuickShareSendItem_Text) _then) = _$RsQuickShareSendItem_TextCopyWithImpl;
@override @useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$RsQuickShareSendItem_TextCopyWithImpl<$Res>
    implements $RsQuickShareSendItem_TextCopyWith<$Res> {
  _$RsQuickShareSendItem_TextCopyWithImpl(this._self, this._then);

  final RsQuickShareSendItem_Text _self;
  final $Res Function(RsQuickShareSendItem_Text) _then;

/// Create a copy of RsQuickShareSendItem
/// with the given fields replaced by the non-null parameter values.
@override @pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(RsQuickShareSendItem_Text(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

// dart format on
