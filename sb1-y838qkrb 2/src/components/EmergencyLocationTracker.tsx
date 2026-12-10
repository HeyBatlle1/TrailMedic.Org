import React, { useState, useEffect, useRef } from 'react';
import { MapPin, Copy, Share2, Wifi, WifiOff, Navigation, Target } from 'lucide-react';
import ActionButton from './ActionButton';
import type { LocationData } from '../types';

interface EmergencyLocationTrackerProps {
  onLocationUpdate?: (location: LocationData) => void;
  autoTrack?: boolean;
}

const EmergencyLocationTracker: React.FC<EmergencyLocationTrackerProps> = ({
  onLocationUpdate,
  autoTrack = true
}) => {
  const [currentLocation, setCurrentLocation] = useState<LocationData | null>(null);
  const [lastKnownLocation, setLastKnownLocation] = useState<LocationData | null>(null);
  const [isTracking, setIsTracking] = useState(false);
  const [isOnline, setIsOnline] = useState(navigator.onLine);
  const [error, setError] = useState<string | null>(null);
  const [watchId, setWatchId] = useState<number | null>(null);
  // Refs so the geolocation callbacks (registered once) see the latest values.
  const watchRef = useRef<number | null>(null);
  const onUpdateRef = useRef(onLocationUpdate);
  onUpdateRef.current = onLocationUpdate;

  // Monitor online status
  useEffect(() => {
    const handleOnline = () => setIsOnline(true);
    const handleOffline = () => setIsOnline(false);
    
    window.addEventListener('online', handleOnline);
    window.addEventListener('offline', handleOffline);
    
    return () => {
      window.removeEventListener('online', handleOnline);
      window.removeEventListener('offline', handleOffline);
    };
  }, []);

  // Load cached location on mount
  useEffect(() => {
    const cached = localStorage.getItem('lastEmergencyLocation');
    if (cached) {
      try {
        const location = JSON.parse(cached);
        setLastKnownLocation(location);
        setCurrentLocation((cur) => cur ?? location);
      } catch (e) {
        console.error('Error loading cached location:', e);
      }
    }
  }, []);

  // Auto-tracking effect
  useEffect(() => {
    if (autoTrack && !isTracking) {
      startTracking();
    }
    
    return () => {
      if (watchRef.current !== null) {
        navigator.geolocation.clearWatch(watchRef.current);
        watchRef.current = null;
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [autoTrack]);

  const updateLocation = (position: GeolocationPosition) => {
    const locationData: LocationData = {
      latitude: position.coords.latitude,
      longitude: position.coords.longitude,
      accuracy: position.coords.accuracy,
      timestamp: Date.now()
    };

    setCurrentLocation(locationData);
    setLastKnownLocation(locationData);
    setError(null);

    // Cache location
    localStorage.setItem('lastEmergencyLocation', JSON.stringify(locationData));

    // Notify parent component
    onUpdateRef.current?.(locationData);
  };

  const handleLocationError = (error: GeolocationPositionError) => {
    let errorMessage = 'Location access denied';
    
    switch (error.code) {
      case error.PERMISSION_DENIED:
        errorMessage = 'Location access denied. Please enable GPS permissions.';
        break;
      case error.POSITION_UNAVAILABLE:
        errorMessage = 'Location information unavailable. Using last known position.';
        break;
      case error.TIMEOUT:
        errorMessage = 'Location request timed out. Retrying...';
        break;
    }
    
    setError(errorMessage);
    console.error('Geolocation error:', error);
  };

  const startTracking = () => {
    if (!navigator.geolocation) {
      setError('Geolocation not supported by this browser');
      return;
    }

    setIsTracking(true);
    setError(null);

    // Get immediate position
    navigator.geolocation.getCurrentPosition(updateLocation, handleLocationError, {
      enableHighAccuracy: true,
      timeout: 10000,
      maximumAge: 30000
    });

    // Start continuous tracking
    const id = navigator.geolocation.watchPosition(updateLocation, handleLocationError, {
      enableHighAccuracy: true,
      timeout: 30000,
      maximumAge: 30000
    });

    watchRef.current = id;
    setWatchId(id);
  };

  const stopTracking = () => {
    if (watchId !== null) {
      navigator.geolocation.clearWatch(watchId);
      watchRef.current = null;
      setWatchId(null);
    }
    setIsTracking(false);
  };

  const formatCoordinates = (location: LocationData) => {
    const lat = location.latitude.toFixed(6);
    const lng = location.longitude.toFixed(6);
    const latDir = location.latitude >= 0 ? 'N' : 'S';
    const lngDir = location.longitude >= 0 ? 'E' : 'W';
    
    return `${Math.abs(parseFloat(lat))}° ${latDir}, ${Math.abs(parseFloat(lng))}° ${lngDir}`;
  };

  const copyCoordinates = async () => {
    const location = currentLocation || lastKnownLocation;
    if (!location) return;

    const coordText = `Emergency Location: ${formatCoordinates(location)}\nAccuracy: ±${Math.round(location.accuracy)}m\nTime: ${new Date(location.timestamp).toLocaleString()}`;
    
    try {
      await navigator.clipboard.writeText(coordText);
      // Could add a toast notification here
    } catch (err) {
      console.error('Failed to copy coordinates:', err);
    }
  };

  const shareLocation = async () => {
    const location = currentLocation || lastKnownLocation;
    if (!location) return;

    const shareText = `🚨 EMERGENCY LOCATION 🚨\n${formatCoordinates(location)}\nAccuracy: ±${Math.round(location.accuracy)}m\nGoogle Maps: https://maps.google.com/?q=${location.latitude},${location.longitude}`;
    
    if (navigator.share) {
      try {
        await navigator.share({
          title: 'Emergency Location',
          text: shareText
        });
      } catch (err) {
        console.error('Error sharing:', err);
      }
    } else {
      // Fallback to clipboard
      try {
        await navigator.clipboard.writeText(shareText);
      } catch (err) {
        console.error('Failed to copy to clipboard:', err);
      }
    }
  };

  const displayLocation = currentLocation || lastKnownLocation;
  const isStale = displayLocation && (Date.now() - displayLocation.timestamp) > 300000; // 5 minutes

  return (
    <div className="bg-gradient-to-br from-red-900 to-red-800 border-2 border-red-600 rounded-lg p-4 shadow-xl">
      <div className="flex items-center justify-between mb-4">
        <div className="flex items-center">
          <div className="bg-red-700 p-2 rounded-lg mr-3">
            <MapPin className="text-white" size={24} />
          </div>
          <div>
            <h3 className="text-white font-bold text-lg">Emergency Location</h3>
            <div className="flex items-center text-sm">
              {isOnline ? (
                <Wifi className="text-green-400 mr-1\" size={14} />
              ) : (
                <WifiOff className="text-yellow-400 mr-1" size={14} />
              )}
              <span className={isOnline ? 'text-green-400' : 'text-yellow-400'}>
                {isOnline ? 'Online' : 'Offline'}
              </span>
              {isTracking && (
                <>
                  <Target className="text-green-400 ml-2 mr-1 animate-pulse" size={14} />
                  <span className="text-green-400">Tracking</span>
                </>
              )}
            </div>
          </div>
        </div>
        
        <div className="flex space-x-2">
          {!isTracking ? (
            <ActionButton
              label=""
              onClick={startTracking}
              icon={<Navigation size={18} />}
              variant="primary"
              className="bg-green-600 hover:bg-green-500"
            />
          ) : (
            <ActionButton
              label=""
              onClick={stopTracking}
              icon={<Target size={18} />}
              variant="secondary"
              className="bg-red-600 hover:bg-red-500"
            />
          )}
        </div>
      </div>

      {error && (
        <div className="bg-red-800/50 border border-red-600 rounded-lg p-3 mb-4">
          <p className="text-red-200 text-sm">{error}</p>
        </div>
      )}

      {displayLocation && (
        <div className="space-y-4">
          {/* Coordinates Display */}
          <div className="bg-black/30 rounded-lg p-4">
            <div className="text-center">
              <p className="text-red-200 text-sm font-medium mb-1">GPS COORDINATES</p>
              <p className="text-white text-xl font-bold font-mono">
                {formatCoordinates(displayLocation)}
              </p>
              <div className="flex justify-center items-center mt-2 text-sm text-red-200">
                <span>Accuracy: ±{Math.round(displayLocation.accuracy)}m</span>
                {isStale && (
                  <span className="ml-2 text-yellow-400">(Last known)</span>
                )}
              </div>
              <p className="text-red-300 text-xs mt-1">
                {new Date(displayLocation.timestamp).toLocaleString()}
              </p>
            </div>
          </div>

          {/* Opens the phone's maps app; nothing is loaded unless tapped */}
          <a
            href={`https://maps.google.com/?q=${displayLocation.latitude},${displayLocation.longitude}`}
            target="_blank"
            rel="noopener noreferrer"
            className="flex min-h-[48px] items-center justify-center rounded-lg border border-red-600 bg-gray-900 px-3 py-2 text-sm font-medium text-white hover:bg-gray-800"
          >
            <Navigation size={16} className="mr-2" />
            Open in Maps
          </a>

          {/* Action Buttons */}
          <div className="grid grid-cols-2 gap-3">
            <ActionButton
              label="Copy Location"
              onClick={copyCoordinates}
              icon={<Copy size={16} />}
              variant="secondary"
              fullWidth
              className="bg-gray-700 hover:bg-gray-600"
            />
            <ActionButton
              label="Share Location"
              onClick={shareLocation}
              icon={<Share2 size={16} />}
              variant="primary"
              fullWidth
              className="bg-green-600 hover:bg-green-500"
            />
          </div>

          {/* Emergency Instructions */}
          <div className="bg-red-800/30 border border-red-600 rounded-lg p-3">
            <p className="text-red-200 text-sm font-medium mb-1">📞 For Emergency Services:</p>
            <p className="text-red-100 text-xs leading-relaxed">
              Provide these exact coordinates to rescue teams. Include accuracy information and timestamp.
            </p>
          </div>
        </div>
      )}

      {!displayLocation && !error && (
        <div className="text-center py-8">
          <Navigation className="text-red-400 mx-auto mb-3 animate-pulse" size={48} />
          <p className="text-red-200 mb-2">Getting your location...</p>
          <p className="text-red-300 text-sm">Make sure GPS is enabled</p>
        </div>
      )}
    </div>
  );
};

export default EmergencyLocationTracker;